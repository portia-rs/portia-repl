//! The REPL layer: reads a command, checks it against [`Type`](crate::ty::Type) tags and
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

use commands::interpret;
pub(crate) use commands::reserved;

/// What a checked line asks for, decided against the [`Env`] alone and
/// done by [`Repl::perform`]. Plain data: in 2b it is what comes out of
/// the check's snapshot of `Env`.
pub(crate) enum Step {
    /// A command for the graph: `input`, `def`, `set` and `defgraph`.
    Send(Command),
    /// A tick's command, and the period of the timer to start once the
    /// graph has built its input.
    Tick { command: Command, period: Duration },
    /// Lines to print: `help` and `graph`.
    Say(Vec<String>),
    /// A listener to add on a binding's node, printing as `name`.
    Watch { name: String, node: Node },
    /// The listener on `name` to remove.
    Unwatch(String),
}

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
            Ok(Some(form)) => interpret(self.env(), &form).and_then(|step| self.perform(step)),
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

    /// Does what a checked line asks for: the one place a line touches the
    /// graph, the clock, the listeners or the output. A watch is checked
    /// against the watches here, since they are not in [`Env`].
    fn perform(&mut self, step: Step) -> Checked<()> {
        match step {
            Step::Send(command) => self.graph.send(command),
            Step::Tick { command, period } => {
                let Command::Tick { name, .. } = &command else {
                    unreachable!("portia-repl: a tick step carries a tick command")
                };
                let name = name.clone();
                self.graph.send(command);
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
            }
            Step::Say(lines) => lines.into_iter().for_each(|line| self.say(line)),
            Step::Watch { name, node } => {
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
            }
            Step::Unwatch(name) => {
                let Some(i) = self
                    .watching
                    .iter()
                    .position(|(watched, _)| *watched == name)
                else {
                    return Err(format!("not watching {name}"));
                };
                let (_, listener) = self.watching.remove(i);
                listener.unlisten();
            }
        }
        Ok(())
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

/// `(input x 0)`: a new input whose type is the literal's.
fn input(env: &Env, name: &Form, literal: &Form) -> Checked<Step> {
    let name = fresh(env, name)?.to_string();
    let literal = literal_of(literal)?;
    let shown = format!("(input {literal})");
    Ok(Step::Send(Command::Input {
        name,
        literal,
        shown,
    }))
}

/// `(tick t 1000)`: an `Int` input that a timer sets to 1, 2, 3, ...,
/// one every 1000 ms, starting at 0.
fn tick(env: &Env, name: &Form, period: &Form) -> Checked<Step> {
    let name = fresh(env, name)?.to_string();
    let period = match period {
        Form::Literal(Literal::Int(ms)) if *ms > 0 => Duration::from_millis(*ms as u64),
        _ => return Err(format!("{period} is not a period in milliseconds")),
    };
    let shown = format!("(tick {})", period.as_millis());
    Ok(Step::Tick {
        command: Command::Tick { name, shown },
        period,
    })
}

/// `(def y (f a b))` or `(def y x)`, of a new name or an existing one.
fn def(env: &Env, name: &Form, definition: &Form) -> Checked<Step> {
    let shown = definition.to_string();
    let bound = match name {
        Form::Symbol(name) => env.binding(name),
        _ => None,
    };
    let Some(binding) = bound else {
        let name = fresh(env, name)?.to_string();
        let (_, def) = check(env, definition, Scope::Top)?;
        let uses = uses(definition);
        return Ok(Step::Send(Command::Define {
            name,
            def,
            shown,
            uses,
        }));
    };
    let Kind::Defined(key) = binding.kind else {
        return Err(format!(
            "{name} is an input, and an input cannot be redefined"
        ));
    };
    let (name, ty) = (binding.name.clone(), binding.ty);
    let (new_ty, def) = check(env, definition, Scope::Top)?;
    let uses = uses(definition);
    // 3: no cycle, through the definitions the bindings have now.
    if let Some(cycle) = cycle(env, &name, &uses) {
        return Err(format!(
            "(def {name} {shown}) would make a cycle: {}",
            cycle.join(" -> ")
        ));
    }
    // 4: the type stays, since dependents were checked against it.
    if new_ty != ty {
        return Err(format!("{name} is {ty}, and {shown} is {new_ty}"));
    }
    Ok(Step::Send(Command::Redefine {
        name,
        key,
        def,
        shown,
        uses,
    }))
}

/// `(defgraph g [a b] (f a b))`: a name for the body, which a call
/// builds afresh with the call's arguments for its parameters. The body
/// names only its parameters, and functions in the registry or defined
/// before it, with their arities; its types are checked at each call.
fn defgraph(env: &Env, name: &Form, params: &Form, body: &Form) -> Checked<Step> {
    if let Form::Symbol(name) = name
        && env.graphdef(name).is_some()
    {
        return Err(format!(
            "{name} is a defgraph, and a defgraph cannot be redefined: \
             the bindings built from it would not follow"
        ));
    }
    let name = fresh(env, name)?;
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
    shape(env, name, &names, body)?;
    Ok(Step::Send(Command::Defgraph(Graphdef {
        name: name.to_string(),
        params: names,
        body: body.clone(),
        shown: format!("(defgraph {name} {params} {body})"),
    })))
}

/// `(set x 5)`: a value for an input, routed to it by its key.
fn set(env: &Env, name: &Form, literal: &Form) -> Checked<Step> {
    let binding = lookup(env, name)?;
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
    Ok(Step::Send(Command::Set { key, literal }))
}

/// `(watch y)`: prints `y = value` now and at every step.
fn watch(env: &Env, name: &Form) -> Checked<Step> {
    let binding = lookup(env, name)?;
    Ok(Step::Watch {
        name: binding.name.clone(),
        node: binding.node,
    })
}

/// `(unwatch y)`: stops the printing `(watch y)` started.
fn unwatch(env: &Env, name: &Form) -> Checked<Step> {
    Ok(Step::Unwatch(lookup(env, name)?.name.clone()))
}

/// `(graph)`: every defgraph, and every binding, its type and its
/// definition.
fn graph(env: &Env) -> Step {
    let graphdefs = env.graphdefs().iter().map(|graph| graph.shown.clone());
    let bindings = env
        .bindings()
        .iter()
        .map(|binding| format!("{} : {} = {}", binding.name, binding.ty, binding.shown));
    Step::Say(graphdefs.chain(bindings).collect())
}
