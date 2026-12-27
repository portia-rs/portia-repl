//! The REPL layer: sends a line to the graph, which reads it and checks it
//! against [`NodeType`](crate::ty::NodeType) tags and the binding
//! namespace, and does the effects that come back. It never handles a
//! binding's value; a literal in a command is the one value it carries,
//! into the graph.

use std::cell::RefCell;
use std::collections::HashMap;
use std::fmt;
use std::rc::Rc;
use std::task::Waker;

use portia::Listener;

use crate::check::Checked;
use crate::clock::{Clock, WallClock};
use crate::graph::{Effect, Graph};
use crate::ty::{Node, Value};

/// The REPL: one running graph, which holds the bindings, and what the
/// REPL keeps outside it: the clock, the watches' listeners and the output.
pub struct Repl {
    graph: Graph,
    /// The listener of each watched binding, by name.
    watching: HashMap<String, Listener>,
    out: Rc<RefCell<Vec<String>>>,
    clock: Box<dyn Clock>,
}

impl Repl {
    /// A REPL with an empty graph, whose ticks run on the wall clock.
    #[must_use]
    pub fn new() -> Repl {
        Repl::with_clock(WallClock)
    }

    /// A REPL whose ticks run on `clock`.
    pub fn with_clock(clock: impl Clock + 'static) -> Repl {
        Repl {
            graph: Graph::new(),
            watching: HashMap::new(),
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
        for effect in self.graph.send(line.to_string()) {
            if let Err(message) = self.perform(effect) {
                self.say(format!("error: {message}"));
            }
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

    fn say(&self, line: String) {
        self.out.borrow_mut().push(line);
    }

    /// Does what a line's transaction asked for: the one place a line
    /// touches the clock, the listeners or the output. The graph has
    /// checked each effect, and recorded its watches in its namespace.
    fn perform(&mut self, effect: Effect) -> Checked<()> {
        match effect {
            Effect::Error(message) => return Err(message),
            Effect::StartTimer { period, input } => {
                let remote = self.graph.runtime().remote_io();
                self.clock.start(period, remote, input);
            }
            Effect::Say(lines) => lines.into_iter().for_each(|line| self.say(line)),
            Effect::Watch { name, node } => {
                let print = Printer {
                    out: self.out.clone(),
                    label: name.clone(),
                };
                let runtime = self.graph.runtime();
                let listener = match node {
                    Node::Cell(cell) => runtime
                        .listen_cell(cell, move |value: &Value| print.line(&value.unquoted())),
                    Node::Stream(stream) => {
                        runtime.listen(stream, move |value: Value| print.line(&value.unquoted()))
                    }
                };
                self.watching.insert(name, listener);
            }
            Effect::Unwatch(name) => {
                #[expect(
                    clippy::unreachable,
                    reason = "the checks unwatch only a name Env records as watched, and each has a listener"
                )]
                let Some(listener) = self.watching.remove(&name) else {
                    unreachable!("portia-repl: the checks unwatch only a watch")
                };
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
