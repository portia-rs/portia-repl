//! `hold`: how a stream becomes a cell. It keeps state, so it's always a
//! binding of its own, and its initial value keeps a cell of its own after
//! the hold has read it.

mod common;

use common::{listing, transcript};
use portia_repl::Repl;

#[test]
fn a_hold_starts_at_its_initial_value_and_follows_its_stream() {
    let mut repl = Repl::new();
    transcript(
        &mut repl,
        &[
            ("(input s Int)", &[]),
            // Before the hold is there, so it never sees it.
            ("(send s 9)", &[]),
            ("(def c (hold s 0))", &[]),
            ("(watch c)", &["c = 0"]),
            ("(send s 1)", &["c = 1"]),
            ("(def y (lift (fn [a] (mul a 10)) c))", &[]),
            ("(watch y)", &["y = 10"]),
            ("(send s 2)", &["c = 2", "y = 20"]),
        ],
    );
}

#[test]
fn a_hold_has_its_stream_s_type() {
    let mut repl = Repl::new();
    for line in [
        "(input s Str)",
        "(defgraph same [a] a)",
        "(def c (hold s \"\"))",
        // Its stream is any graph expression that is one.
        "(def d (hold (same s) \"d\"))",
    ] {
        repl.run(line);
    }
    assert_eq!(
        listing(&mut repl)[1..],
        [
            "s : Stream Str = (input Str)",
            "c : Cell Str = (hold s \"\")",
            "d : Cell Str = (hold (same s) \"d\")",
        ]
    );
}

#[test]
fn a_hold_follows_a_stream_that_is_redefined_and_keeps_its_value() {
    let mut repl = Repl::new();
    transcript(
        &mut repl,
        &[
            ("(input a Int)", &[]),
            ("(input b Int)", &[]),
            ("(def s a)", &[]),
            ("(def c (hold s 0))", &[]),
            ("(watch c)", &["c = 0"]),
            ("(send a 1)", &["c = 1"]),
            ("(def s b)", &[]),
            ("(send a 2)", &[]),
            ("(send b 3)", &["c = 3"]),
        ],
    );
}

#[test]
fn redefining_a_hold_starts_it_again() {
    let mut repl = Repl::new();
    transcript(
        &mut repl,
        &[
            ("(input s Int)", &[]),
            ("(def c (hold s 0))", &[]),
            ("(watch c)", &["c = 0"]),
            ("(send s 1)", &["c = 1"]),
            ("(def c (hold s 5))", &["c = 5"]),
            ("(send s 2)", &["c = 2"]),
            // A cell of the same type can take its place, and give it back.
            ("(def c (lift (fn [a] (neg a)) 7))", &["c = -7"]),
            ("(send s 3)", &[]),
            ("(def c (hold s 0))", &["c = 0"]),
        ],
    );
}

#[test]
fn a_hold_is_its_node_and_its_slot_besides_the_binding() {
    let mut repl = Repl::new();
    repl.run("(input s Int)");
    let before = repl.live_nodes();
    // Four for the binding, the hold, and the slot of its initial value.
    repl.run("(def c (hold s 0))");
    assert_eq!(repl.live_nodes() - before, 4 + 2);
    // The new hold and slot replace the old.
    repl.run("(def c (hold s 1))");
    assert_eq!(repl.live_nodes() - before, 4 + 2);
    // A constant has no slot, so the old one is collected.
    repl.run("(def c 1)");
    assert_eq!(repl.live_nodes() - before, 4 + 1);
}

#[test]
fn each_refusal_of_a_hold_touches_nothing() {
    const NESTED: &str = "error: a hold keeps state, so it has to be a binding of its own: def it, and use its name here";
    let mut repl = Repl::new();
    for line in [
        "(input s Int)",
        "(input x-in Int)",
        "(def x (hold x-in 0))",
        "(defgraph same [a] a)",
        "(def c (hold s 0))",
        "(watch c)",
    ] {
        repl.run(line);
    }
    let before = listing(&mut repl);
    let nodes = repl.live_nodes();
    transcript(
        &mut repl,
        &[
            // Inside anything else, a hold would have no name.
            ("(def y (lift (fn [a] a) (hold s 0)))", &[NESTED]),
            ("(def y (same (hold s 0)))", &[NESTED]),
            ("(def y (hold (hold s 0) 0))", &[NESTED]),
            ("(defgraph held [s] (hold s 0))", &[NESTED]),
            (
                "(defgraph held [s] (lift (fn [a] a) (hold s 0)))",
                &[NESTED],
            ),
            (
                "(def y (lift (fn [a] (hold a 0)) x))",
                &[
                    "error: hold is a graph form, which builds nodes, and a function's body only computes a value",
                ],
            ),
            (
                "(def y (hold x 0))",
                &["error: x is a cell, and a hold takes a stream"],
            ),
            (
                "(def y (hold 1 0))",
                &["error: 1 is a cell, and a hold takes a stream"],
            ),
            ("(def y (hold q 0))", &["error: no binding named q"]),
            // Its initial value isn't something it follows.
            (
                "(def y (hold s x))",
                &[
                    "error: x is not an initial value: a hold starts at a literal, (sample cell) or (default hold)",
                ],
            ),
            (
                "(def y (hold s true))",
                &["error: s is Stream Int, and true is Bool"],
            ),
            (
                "(def y (hold s))",
                &["error: hold takes a stream and an initial value"],
            ),
            (
                "(def y (hold s 0 1))",
                &["error: hold takes a stream and an initial value"],
            ),
            (
                "(def s (hold s 0))",
                &["error: s is an input, and an input cannot be redefined"],
            ),
            (
                "(def c (hold c 0))",
                &["error: c is a cell, and a hold takes a stream"],
            ),
            (
                "(def hold 1)",
                &["error: hold is a form, and cannot be a name"],
            ),
        ],
    );
    assert_eq!(listing(&mut repl), before);
    assert_eq!(repl.live_nodes(), nodes);
    transcript(&mut repl, &[("(send s 5)", &["c = 5"])]);
}
