//! ADR 0003: is rebuilding a binding with `sample` the same as a switch per
//! slot?
//!
//! A named `hold` over a stream `a` has its input moved to a stream `b`,
//! two ways:
//!
//! - **slot switch**: the hold's input is a `switch_stream` over a cell of
//!   streams, and the swap sends `b` into it. The hold itself is never
//!   rebuilt. This is Mema's ADR 008, a switch on every edge.
//! - **rebuild**: the binding is a `switch_cell` over a hold of cells, as
//!   the REPL builds every binding today. The swap is a `construct` that
//!   builds a fresh hold over `b`, starting from a `sample` of the old one.
//!
//! Each scenario is a list of instants, and each instant is a set of sends
//! in one transaction. The run prints every value the binding's listener sees
//! under each build, and whether the two traces agree.

use std::cell::RefCell;
use std::rc::Rc;

use portia::prelude::*;

/// One send.
#[derive(Clone, Copy, Debug)]
enum Send {
    /// A value on stream `a`.
    A(i64),
    /// A value on stream `b`.
    B(i64),
    /// Move the hold's input from `a` to `b`.
    Swap,
}

/// The inputs of one build, `a`, `b` and the swap, and the cell whose
/// values the listener records.
type Built = (Input<i64>, Input<i64>, Input<()>, Cell<i64>);

/// The hold's input is switched; the hold stays.
fn slot_switch(graph: &mut Runtime) -> Built {
    graph.build(|b| {
        let (a, a_in) = b.input::<i64>();
        let (bs, b_in) = b.input::<i64>();
        let (swap, swap_in) = b.input::<()>();
        let (a, bs) = (a.share(b), bs.share(b));
        let source = swap.map(move |()| bs).hold(b, a);
        b.depends(&source, &[&bs]);
        let binding = source.switch_stream(b).hold(b, 0);
        (a_in, b_in, swap_in, binding)
    })
}

/// The binding is switched to a new hold, which starts from a sample of
/// the old.
fn rebuild(graph: &mut Runtime) -> Built {
    graph.build(|b| {
        let (a, a_in) = b.input::<i64>();
        let (bs, b_in) = b.input::<i64>();
        let (swap, swap_in) = b.input::<()>();
        let first = a.hold(b, 0);
        let bs = bs.share(b);
        let built = swap.construct(b, move |b, ()| {
            let current = *first.sample(b);
            bs.hold(b, current)
        });
        b.depends(&built, &[&bs, &first]);
        let binding = built.hold(b, first).switch_cell(b);
        (a_in, b_in, swap_in, binding)
    })
}

/// Every value the binding's listener sees, running `instants` on a fresh
/// graph from `build`.
fn trace(build: fn(&mut Runtime) -> Built, instants: &[&[Send]]) -> Vec<i64> {
    let mut graph = Runtime::local();
    let (a, b, swap, binding) = build(&mut graph);
    let seen: Rc<RefCell<Vec<i64>>> = Rc::default();
    let into = seen.clone();
    let _listener = graph.listen_cell(binding, move |value: &i64| {
        into.borrow_mut().push(*value);
    });
    for instant in instants {
        graph.transaction(|t| {
            for send in *instant {
                match *send {
                    Send::A(v) => t.send(a, v),
                    Send::B(v) => t.send(b, v),
                    Send::Swap => t.send(swap, ()),
                }
            }
        });
    }
    seen.take()
}

fn show(instants: &[&[Send]]) -> String {
    instants
        .iter()
        .map(|instant| {
            let sends: Vec<String> = instant.iter().map(|s| format!("{s:?}")).collect();
            format!("[{}]", sends.join(" "))
        })
        .collect::<Vec<_>>()
        .join(" ")
}

fn main() {
    let scenarios: [(&str, &[&[Send]]); 4] = [
        (
            "one send per instant",
            &[
                &[Send::A(1)],
                &[Send::A(2)],
                &[Send::Swap],
                &[Send::B(10)],
                &[Send::A(3)],
                &[Send::B(20)],
            ],
        ),
        (
            "the swap with an event on a",
            &[&[Send::A(1)], &[Send::Swap, Send::A(2)], &[Send::B(10)]],
        ),
        (
            "the swap with an event on b",
            &[&[Send::A(1)], &[Send::Swap, Send::B(10)], &[Send::B(20)]],
        ),
        (
            "the swap with events on both",
            &[
                &[Send::A(1)],
                &[Send::Swap, Send::A(2), Send::B(10)],
                &[Send::B(20)],
            ],
        ),
    ];
    for (name, instants) in scenarios {
        let switched = trace(slot_switch, instants);
        let rebuilt = trace(rebuild, instants);
        let verdict = if switched == rebuilt {
            "same"
        } else {
            "DIFFER"
        };
        println!("{name}: {verdict}");
        println!("  instants      {}", show(instants));
        println!("  slot switch   {switched:?}");
        println!("  rebuild       {rebuilt:?}");
    }
}
