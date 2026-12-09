//! The scripted-input harness the completion tests share.

#![allow(dead_code)]

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread;
use std::time::Duration;

use portia::{Input, RemoteIo};
use portia_repl::Repl;
use portia_repl::clock::Clock;
use portia_repl::env::Kind;
use portia_repl::graph::{Command, Def, Graph};
use portia_repl::registry;
use portia_repl::route::Key;
use portia_repl::ty::{Literal, Node};

/// A script step that fires every timer once and pumps, in place of a
/// command.
pub const TICK: &str = "<tick>";

/// Runs each command and checks what it printed. Lines are compared as
/// sorted lists: two watches that step in one transaction print in the
/// order their listeners run, which RFD 2 says not to rely on.
pub fn transcript(repl: &mut Repl, steps: &[(&str, &[&str])]) {
    ticking(repl, &Ticks::default(), steps);
}

/// [`transcript`], where a [`TICK`] step fires the timers of `ticks`.
pub fn ticking(repl: &mut Repl, ticks: &Ticks, steps: &[(&str, &[&str])]) {
    for (command, expected) in steps {
        let mut printed = if *command == TICK {
            ticks.fire();
            repl.pump()
        } else {
            repl.run(command)
        };
        let mut expected: Vec<&str> = expected.to_vec();
        printed.sort();
        expected.sort();
        assert_eq!(printed, expected, "after `{command}`");
    }
}

/// The `graph` listing, in definition order.
pub fn listing(repl: &mut Repl) -> Vec<String> {
    repl.run("(graph)")
}

/// A REPL whose timers fire when the test says.
pub fn with_manual_clock() -> (Repl, Ticks) {
    let ticks = Ticks::default();
    (Repl::with_clock(ManualClock(ticks.0.clone())), ticks)
}

struct Timer {
    step: Sender<()>,
    sent: Receiver<()>,
}

/// A clock whose timers are threads that send the next count through
/// their remote when the test fires them, and say when they have.
struct ManualClock(Rc<RefCell<Vec<Timer>>>);

impl Clock for ManualClock {
    fn start(&mut self, _period: Duration, remote: RemoteIo, input: Input<i64>) {
        let (step, steps) = mpsc::channel();
        let (sent_by, sent) = mpsc::channel();
        thread::spawn(move || {
            for count in 1.. {
                if steps.recv().is_err() {
                    break;
                }
                remote.send(input, count).expect("the runtime is there");
                if sent_by.send(()).is_err() {
                    break;
                }
            }
        });
        self.0.borrow_mut().push(Timer { step, sent });
    }
}

/// The test's side of the manual clock.
#[derive(Default)]
pub struct Ticks(Rc<RefCell<Vec<Timer>>>);

impl Ticks {
    /// Fires every timer once, and returns when each has sent; the sends
    /// wait for the REPL's pump.
    pub fn fire(&self) {
        for timer in self.0.borrow().iter() {
            timer.step.send(()).expect("the timer is running");
            timer.sent.recv().expect("the timer sent");
        }
    }

    /// How many timers have been started.
    pub fn timers(&self) -> usize {
        self.0.borrow().len()
    }
}

/// A registry function over arguments, for driving the graph API past the
/// REPL.
pub fn apply(function: &str, args: Vec<Def>) -> Def {
    Def::Apply(registry::named(function).next().unwrap().wire, args)
}

/// A new defined binding called `name`, which the graph's `Env` keeps: its
/// node, and the key its redefinitions are routed by.
pub fn define(graph: &mut Graph, name: &str, def: Def) -> (Node, Key) {
    graph.send(Command::Define {
        name: name.to_string(),
        def,
        shown: String::new(),
        uses: Vec::new(),
    });
    let binding = graph.env().binding(name).expect("just defined");
    match binding.kind {
        Kind::Defined(key) => (binding.node, key),
        _ => unreachable!(),
    }
}

/// Redefines the binding `name` past the REPL's checks.
pub fn redefine(graph: &mut Graph, name: &str, key: Key, def: Def) {
    graph.send(Command::Redefine {
        name: name.to_string(),
        key,
        def,
        shown: String::new(),
        uses: Vec::new(),
    });
}

/// A new `Int` input called `name`, which the graph's `Env` keeps.
pub fn int_input(graph: &mut Graph, name: &str, n: i64) -> Node {
    graph.send(Command::Input {
        name: name.to_string(),
        literal: Literal::Int(n),
        shown: String::new(),
    });
    graph.env().binding(name).expect("just declared").node
}
