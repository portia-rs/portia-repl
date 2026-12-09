//! The REPL layer: reads a command, checks it against [`Type`](crate::ty::Type) tags and
//! the binding namespace, and only then touches the graph. It never handles
//! a binding's value; a literal in a command is the one value it carries,
//! into the graph.

use std::cell::RefCell;
use std::fmt;
use std::rc::Rc;
use std::task::Waker;

use portia::Listener;

use crate::check::Checked;
use crate::clock::{Clock, WallClock};
use crate::env::{Binding, Env, Kind};
use crate::graph::{Command, Graph};
use crate::interpret::{Step, interpret};
use crate::read::read;
use crate::ty::Node;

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
