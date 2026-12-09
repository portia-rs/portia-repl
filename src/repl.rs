//! The REPL layer: reads a command, checks it against [`Type`] tags and
//! the binding namespace, and only then touches the graph. It never handles
//! a binding's value; a literal in a command is the one value it carries,
//! into the graph.

use std::cell::RefCell;
use std::fmt;
use std::rc::Rc;
use std::task::Waker;
use std::time::Duration;

use portia::Listener;

use crate::check::{
    Checked, Scope, check, cycle, fresh, identifier, literal_of, lookup, shape, uses,
};
use crate::clock::{Clock, WallClock};
use crate::env::{Binding, Env, Graphdef, Kind};
use crate::graph::{Command, Graph};
use crate::read::{Form, read};
use crate::registry;
use crate::ty::{Literal, Node};

mod commands;

pub(crate) use commands::reserved;

/// The REPL: one running graph, which holds the bindings in its [`Env`],
/// and what it has printed.
pub struct Repl {
    graph: Graph,
    watching: Vec<(String, Listener)>,
    out: Rc<RefCell<Vec<String>>>,
    clock: Box<dyn Clock>,
}

impl Repl {
    /// A REPL with an empty graph, whose ticks run on the wall clock.
    pub fn new() -> Repl {
        Repl::with_clock(WallClock)
    }

    /// A REPL whose ticks run on `clock`.
    pub fn with_clock(clock: impl Clock + 'static) -> Repl {
        Repl {
            graph: Graph::new(),
            watching: Vec::new(),
            out: Rc::default(),
            clock: Box::new(clock),
        }
    }

    /// Registers the waker a tick's send wakes, so the driver knows to
    /// [`pump`](Repl::pump).
    pub fn set_waker(&mut self, waker: Waker) {
        self.graph.runtime().set_waker(waker);
    }

    /// Runs the ticks sent since the last pump, each a transaction of its
    /// own, and returns what they printed.
    pub fn pump(&mut self) -> Vec<String> {
        self.graph.runtime().pump();
        self.out.take()
    }

    /// RFD 1's order shuffle, for a test that shows nothing printed depends
    /// on the order nodes evaluate in.
    pub fn set_shuffle_seed(&mut self, seed: Option<u64>) {
        self.graph.runtime().set_shuffle_seed(seed);
    }

    /// Runs one line, and returns what it printed, watch lines included.
    pub fn run(&mut self, line: &str) -> Vec<String> {
        let result = match read(line) {
            Ok(None) => Ok(()),
            Ok(Some(form)) => self.command(&form),
            Err(message) => Err(message),
        };
        if let Err(message) = result {
            self.say(format!("error: {message}"));
        }
        self.out.take()
    }

    /// The number of live nodes after a collection: how a test shows that a
    /// rejected command left the graph unchanged.
    pub fn live_nodes(&mut self) -> usize {
        let runtime = self.graph.runtime();
        runtime.collect_garbage();
        runtime.live_nodes()
    }

    /// The namespace, sampled from the graph.
    fn env(&self) -> &Env {
        self.graph.env()
    }

    fn say(&self, line: String) {
        self.out.borrow_mut().push(line);
    }

    /// `(input x 0)`: a new input whose type is the literal's.
    fn input(&mut self, name: &Form, literal: &Form) -> Checked<()> {
        let name = fresh(self.env(), name)?.to_string();
        let literal = literal_of(literal)?;
        let shown = format!("(input {literal})");
        self.graph.send(Command::Input {
            name,
            literal,
            shown,
        });
        Ok(())
    }

    /// `(tick t 1000)`: an `Int` input that a timer sets to 1, 2, 3, ...,
    /// one every 1000 ms, starting at 0.
    fn tick(&mut self, name: &Form, period: &Form) -> Checked<()> {
        let name = fresh(self.env(), name)?.to_string();
        let period = match period {
            Form::Literal(Literal::Int(ms)) if *ms > 0 => Duration::from_millis(*ms as u64),
            _ => return Err(format!("{period} is not a period in milliseconds")),
        };
        let shown = format!("(tick {})", period.as_millis());
        self.graph.send(Command::Tick {
            name: name.clone(),
            shown,
        });
        let Some(Binding {
            kind: Kind::Tick(input),
            ..
        }) = self.env().binding(&name)
        else {
            unreachable!("portia-repl: a tick command makes a tick")
        };
        let input = *input;
        let remote = self.graph.runtime().remote_io();
        self.clock.start(period, remote, input);
        Ok(())
    }

    /// `(def y (f a b))` or `(def y x)`, of a new name or an existing one.
    fn def(&mut self, name: &Form, definition: &Form) -> Checked<()> {
        let shown = definition.to_string();
        let bound = match name {
            Form::Symbol(name) => self.env().binding(name),
            _ => None,
        };
        let Some(binding) = bound else {
            let name = fresh(self.env(), name)?.to_string();
            let (_, def) = check(self.env(), definition, Scope::Top)?;
            let uses = uses(definition);
            self.graph.send(Command::Define {
                name,
                def,
                shown,
                uses,
            });
            return Ok(());
        };
        let Kind::Defined(key) = binding.kind else {
            return Err(format!(
                "{name} is an input, and an input cannot be redefined"
            ));
        };
        let (name, ty) = (binding.name.clone(), binding.ty);
        let (new_ty, def) = check(self.env(), definition, Scope::Top)?;
        let uses = uses(definition);
        // 3: no cycle, through the definitions the bindings have now.
        if let Some(cycle) = cycle(self.env(), &name, &uses) {
            return Err(format!(
                "(def {name} {shown}) would make a cycle: {}",
                cycle.join(" -> ")
            ));
        }
        // 4: the type stays, since dependents were checked against it.
        if new_ty != ty {
            return Err(format!("{name} is {ty}, and {shown} is {new_ty}"));
        }
        self.graph.send(Command::Redefine {
            name,
            key,
            def,
            shown,
            uses,
        });
        Ok(())
    }

    /// `(defgraph g [a b] (f a b))`: a name for the body, which a call
    /// builds afresh with the call's arguments for its parameters. The body
    /// names only its parameters, and functions in the registry or defined
    /// before it, with their arities; its types are checked at each call.
    fn defgraph(&mut self, name: &Form, params: &Form, body: &Form) -> Checked<()> {
        if let Form::Symbol(name) = name
            && self.env().graphdef(name).is_some()
        {
            return Err(format!(
                "{name} is a defgraph, and a defgraph cannot be redefined: \
                 the bindings built from it would not follow"
            ));
        }
        let name = fresh(self.env(), name)?;
        if registry::named(name).next().is_some() {
            return Err(format!("{name} is a function in the registry"));
        }
        let Form::Vector(forms) = params else {
            return Err(format!("{params} is not a vector of parameters"));
        };
        let mut names: Vec<String> = Vec::with_capacity(forms.len());
        for form in forms {
            let param = match form {
                Form::Symbol(param) if identifier(param) => param,
                _ => return Err(format!("{form} cannot be a name")),
            };
            if names.contains(param) {
                return Err(format!("{params} names {param} twice"));
            }
            names.push(param.clone());
        }
        shape(self.env(), name, &names, body)?;
        self.graph.send(Command::Defgraph(Graphdef {
            name: name.to_string(),
            params: names,
            body: body.clone(),
            shown: format!("(defgraph {name} {params} {body})"),
        }));
        Ok(())
    }

    /// `(set x 5)`: a value for an input, routed to it by its key.
    fn set(&mut self, name: &Form, literal: &Form) -> Checked<()> {
        let binding = lookup(self.env(), name)?;
        let name = &binding.name;
        let key = match binding.kind {
            Kind::Input(key) => key,
            Kind::Tick(_) => return Err(format!("{name} is a tick, which its timer sets")),
            Kind::Defined(_) => return Err(format!("{name} is not an input")),
        };
        let ty = binding.ty;
        let literal = literal_of(literal)?;
        if literal.ty() != ty {
            return Err(format!("{name} is {ty}, and {literal} is {}", literal.ty()));
        }
        self.graph.send(Command::Set { key, literal });
        Ok(())
    }

    /// `(watch y)`: prints `y = value` now and at every step.
    fn watch(&mut self, name: &Form) -> Checked<()> {
        let binding = lookup(self.env(), name)?;
        let (name, node) = (binding.name.clone(), binding.node);
        if self.watching.iter().any(|(watched, _)| *watched == name) {
            return Err(format!("already watching {name}"));
        }
        let print = Printer {
            out: self.out.clone(),
            label: name.clone(),
        };
        let runtime = self.graph.runtime();
        let listener = match node {
            Node::IntCell(cell) => runtime.listen_cell(cell, move |n| print.line(n)),
            Node::BoolCell(cell) => runtime.listen_cell(cell, move |p| print.line(p)),
            Node::StrCell(cell) => runtime.listen_cell(cell, move |text| print.line(text)),
        };
        self.watching.push((name, listener));
        Ok(())
    }

    /// `(unwatch y)`: stops the printing `(watch y)` started.
    fn unwatch(&mut self, name: &Form) -> Checked<()> {
        let name = &lookup(self.env(), name)?.name;
        let Some(i) = self
            .watching
            .iter()
            .position(|(watched, _)| watched == name)
        else {
            return Err(format!("not watching {name}"));
        };
        let (_, listener) = self.watching.remove(i);
        listener.unlisten();
        Ok(())
    }

    /// `(graph)`: every defgraph, and every binding, its type and its
    /// definition.
    fn graph(&self) {
        for graph in self.env().graphdefs() {
            self.say(graph.shown.clone());
        }
        for binding in self.env().bindings() {
            self.say(format!(
                "{} : {} = {}",
                binding.name, binding.ty, binding.shown
            ));
        }
    }
}

impl Default for Repl {
    fn default() -> Repl {
        Repl::new()
    }
}

/// What a watch's listener prints with.
struct Printer {
    out: Rc<RefCell<Vec<String>>>,
    label: String,
}

impl Printer {
    fn line(&self, value: &impl fmt::Display) {
        let line = format!("{} = {value}", self.label);
        self.out.borrow_mut().push(line);
    }
}
