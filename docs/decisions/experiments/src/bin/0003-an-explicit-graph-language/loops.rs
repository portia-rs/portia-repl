//! Can a binding accumulate through a `hold` that reads itself, once
//! bindings are switches that a redefinition rebuilds?
//!
//! Each binding is built as the REPL builds one: a cell's is a
//! `switch_cell` over a hold of its definitions, a stream's a
//! `switch_stream`, and a redefinition is an event that carries the nodes
//! its definition names. Two loops:
//!
//! - **self**: `c` names itself in its first definition,
//!   `(hold (snapshot (fn [e c] (add e c)) s c) 0)`, and is then redefined
//!   to subtract, starting from `(sample c)`.
//! - **redefined**: `c` holds `s`, `t` snapshots `c`, and `c` is then
//!   redefined to hold `t`, starting from `(sample c)`.
//!
//! The run prints every value `c`'s listener sees, and the values the
//! definitions call for.

use std::cell::RefCell;
use std::rc::Rc;

use portia::Shared;
use portia::prelude::*;

/// Records what `c` holds, and every step after.
fn record(graph: &mut Runtime, c: Cell<i64>) -> Rc<RefCell<Vec<i64>>> {
    let seen = Rc::new(RefCell::new(Vec::new()));
    let log = seen.clone();
    graph
        .listen_cell(c, move |value| log.borrow_mut().push(*value))
        .keep();
    seen
}

fn names_itself() -> Vec<i64> {
    let mut graph = Runtime::local();
    let (s_in, redefine, s, c) = graph.build(|b| {
        let (s, s_in) = b.input::<i64>();
        let s = s.share(b);
        let (redefinitions, redefine) = b.input::<(Shared<i64>, Cell<i64>)>();
        let (forward, c_loop) = b.cell_loop::<i64>();
        let first = s.snapshot(forward, |e, c| c + e).hold(b, 0);
        let c = redefinitions
            .construct(b, |b, (s, c)| {
                let now = *c.sample(b);
                s.snapshot(c, |e, c| c - e).hold(b, now)
            })
            .hold(b, first)
            .switch_cell(b);
        c_loop.close(b, c);
        (s_in, redefine, s, c)
    });
    let seen = record(&mut graph, c);
    for event in [1, 2, 3] {
        graph.send(s_in, event);
    }
    graph.send(redefine, (s, c));
    for event in [1, 2] {
        graph.send(s_in, event);
    }
    seen.take()
}

fn closed_by_a_redefinition() -> Vec<i64> {
    let mut graph = Runtime::local();
    let (s_in, redefine, t, c) = graph.build(|b| {
        let (s, s_in) = b.input::<i64>();
        let s = s.share(b);
        let (redefinitions, redefine) = b.input::<(Shared<i64>, Cell<i64>)>();
        let first = s.hold(b, 0);
        let c = redefinitions
            .construct(b, |b, (t, c)| {
                let now = *c.sample(b);
                t.hold(b, now)
            })
            .hold(b, first)
            .switch_cell(b);
        let sum = s.snapshot(c, |e, c| c + e).share(b);
        let t = b.constant(sum).switch_stream(b).share(b);
        (s_in, redefine, t, c)
    });
    // The REPL's namespace keeps `t`; here a listener does.
    graph.listen(t, |_| ()).keep();
    let seen = record(&mut graph, c);
    graph.send(s_in, 5);
    graph.send(redefine, (t, c));
    for event in [1, 2] {
        graph.send(s_in, event);
    }
    seen.take()
}

pub fn main() {
    let report = |name: &str, seen: &[i64], wanted: &[i64]| {
        let verdict = if seen == wanted { "agree" } else { "DIFFER" };
        println!("{name}: {verdict}");
        println!("  seen          {seen:?}");
        println!("  called for    {wanted:?}");
    };
    report(
        "c names itself, then is redefined",
        &names_itself(),
        &[0, 1, 3, 6, 6, 5, 3],
    );
    report(
        "a redefinition closes the loop through t",
        &closed_by_a_redefinition(),
        &[0, 5, 5, 6, 8],
    );
}
