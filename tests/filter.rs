//! `filter` keeps some of a stream's events, and `merge` joins two streams.
//! With `hold` and `snapshot`, they build what the language leaves out:
//! `gate`, `once` and `or_else`.

mod common;

use common::{listing, transcript};
use portia_repl::Repl;

#[test]
fn a_filter_keeps_the_events_its_fn_is_true_for() {
    let mut repl = Repl::new();
    transcript(
        &mut repl,
        &[
            ("(input s Int)", &[]),
            ("(def t (filter (fn [e] (gt e 2)) s))", &[]),
            ("(watch t)", &[]),
            ("(send s 1)", &[]),
            ("(send s 3)", &["t = 3"]),
            ("(send s 2)", &[]),
            // The events carry on as they were, whatever type they are.
            ("(input w Str)", &[]),
            ("(def full (filter (fn [e] (not (eq e \"\"))) w))", &[]),
            ("(watch full)", &[]),
            ("(send w \"\")", &[]),
            ("(send w \"hi\")", &["full = hi"]),
        ],
    );
}

#[test]
fn a_filter_reads_cells_so_it_can_be_a_gate() {
    let mut repl = Repl::new();
    transcript(
        &mut repl,
        &[
            ("(input s Int)", &[]),
            ("(input g-in Bool)", &[]),
            ("(def g (hold g-in false))", &[]),
            ("(def t (filter (fn [e open] open) s g))", &[]),
            ("(watch t)", &[]),
            ("(send s 1)", &[]),
            ("(send g-in true)", &[]),
            ("(send s 2)", &["t = 2"]),
            ("(send g-in false)", &[]),
            ("(send s 3)", &[]),
            // Five cells, and the event is still the first parameter.
            (
                "(def t (filter (fn [e a b c d f] (eq e (add a (add b (add c (add d f)))))) s 1 2 3 4 5))",
                &[],
            ),
            ("(send s 14)", &[]),
            ("(send s 15)", &["t = 15"]),
        ],
    );
}

#[test]
fn once_is_a_filter_on_a_flag_its_stream_sets() {
    let mut repl = Repl::new();
    transcript(
        &mut repl,
        &[
            ("(input s Int)", &[]),
            ("(def done (hold (map (fn [e] true) s) false))", &[]),
            // It reads the flag from before the event that sets it.
            ("(def first (filter (fn [e done] (not done)) s done))", &[]),
            ("(watch first)", &[]),
            ("(send s 7)", &["first = 7"]),
            ("(send s 8)", &[]),
            // A redefinition can keep the flag, or reset it.
            ("(def done (hold (map (fn [e] true) s) (sample done)))", &[]),
            ("(send s 9)", &[]),
            ("(def done (hold (map (fn [e] true) s) false))", &[]),
            ("(send s 10)", &["first = 10"]),
        ],
    );
}

#[test]
fn a_merge_has_both_streams_events_and_calls_its_fn_only_for_two_at_once() {
    for seed in 0..16 {
        let mut repl = Repl::new();
        repl.set_shuffle_seed(Some(seed));
        transcript(
            &mut repl,
            &[
                ("(input s Int)", &[]),
                ("(input t Int)", &[]),
                ("(def m (merge (fn [a b] (sub a b)) s t))", &[]),
                ("(watch m)", &[]),
                ("(send s 5)", &["m = 5"]),
                ("(send t 6)", &["m = 6"]),
                // Two streams from one input fire in one instant.
                ("(def ten (map (fn [e] (mul e 10)) s))", &[]),
                ("(def m (merge (fn [a b] (sub a b)) ten s))", &[]),
                ("(send s 2)", &["m = 18"]),
                ("(def m (merge (fn [a b] (sub a b)) s ten))", &[]),
                ("(send s 2)", &["m = -18"]),
                // The left one winning is `or_else`.
                ("(def m (merge (fn [a b] a) ten s))", &[]),
                ("(send s 2)", &["m = 20"]),
                // One stream can be both.
                ("(def m (merge (fn [a b] (add a b)) s s))", &[]),
                ("(send s 2)", &["m = 4"]),
            ],
        );
    }
}

#[test]
fn merges_nest_and_mix_with_filters() {
    let mut repl = Repl::new();
    transcript(
        &mut repl,
        &[
            ("(input s Int)", &[]),
            // Three streams, combined from the inside out.
            (
                "(def fizzbuzz (merge (fn [a b] (cat a b)) (map (fn [e] \"Fizz\") (filter (fn [e] (eq (mod e 3) 0)) s)) (merge (fn [a b] (cat a b)) (map (fn [e] \"Buzz\") (filter (fn [e] (eq (mod e 5) 0)) s)) (map (fn [e] \"!\") (filter (fn [e] (gt e 9)) s)))))",
                &[],
            ),
            ("(def last (hold fizzbuzz \"none\"))", &[]),
            ("(watch last)", &["last = none"]),
            ("(send s 1)", &[]),
            ("(send s 3)", &["last = Fizz"]),
            ("(send s 5)", &["last = Buzz"]),
            ("(send s 11)", &["last = !"]),
            ("(send s 15)", &["last = FizzBuzz!"]),
        ],
    );
}

#[test]
fn a_filter_is_two_nodes_and_a_merge_three_besides_the_binding() {
    let mut repl = Repl::new();
    repl.run("(input s Int)");
    repl.run("(def x true)");
    let start = repl.live_nodes();
    repl.run("(def t (filter (fn [e a b] a) s x x))");
    assert_eq!(repl.live_nodes(), start + 2 + 5);
    let start = repl.live_nodes();
    repl.run("(def m (merge (fn [a b] a) s t))");
    assert_eq!(repl.live_nodes(), start + 3 + 5);
}

#[test]
fn each_refusal_of_a_filter_or_a_merge_touches_nothing() {
    let mut repl = Repl::new();
    for line in [
        "(input s Int)",
        "(input w Str)",
        "(def x 1)",
        "(def t (filter (fn [e] (gt e 0)) s))",
        "(watch t)",
    ] {
        repl.run(line);
    }
    let before = listing(&mut repl);
    let nodes = repl.live_nodes();
    transcript(
        &mut repl,
        &[
            (
                "(def u (filter (fn [e] (add e 1)) s))",
                &["error: (add e 1) is Int, and this filter's function has to give Bool"],
            ),
            (
                "(def u (filter (fn [e] true) x))",
                &["error: x is a cell, and a filter takes a stream"],
            ),
            (
                "(def u (filter (fn [e a] true) s t))",
                &["error: t is a stream, and a filter takes only cells after its stream"],
            ),
            (
                "(def u (filter (fn [e] true)))",
                &["error: filter takes a fn, a stream and any cells its fn reads"],
            ),
            (
                "(def u (filter (fn [e a] true) s))",
                &["error: the fn takes 2 parameters, and the filter passes it 1 event"],
            ),
            (
                "(def u (filter (fn [e] (gt e x)) s))",
                &["error: x is a cell, and a fn sees only its parameters: pass x to the filter"],
            ),
            // A merge is of two streams that carry one type, and so is its fn.
            (
                "(def u (merge (fn [a b] a) s w))",
                &[
                    "error: a merge's streams carry one type, and s is Stream Int, and w is Stream Str",
                ],
            ),
            (
                "(def u (merge (fn [a b] (eq a b)) s t))",
                &["error: (eq a b) is Bool, and this merge's function has to give Int"],
            ),
            (
                "(def u (merge (fn [a b] a) s x))",
                &["error: x is a cell, and a merge takes two streams"],
            ),
            (
                "(def u (merge (fn [a] a) s))",
                &["error: merge takes a fn and two streams"],
            ),
            (
                "(def u (merge (fn [a b c] a) s s s))",
                &["error: merge takes a fn and two streams"],
            ),
            (
                "(def u (merge (fn [a] a) s t))",
                &["error: the fn takes 1 parameter, and the merge passes it 2 events"],
            ),
            (
                "(def u (merge s t))",
                &["error: merge takes a fn and two streams"],
            ),
            (
                "(def u (merge (fn [a b] x) s t))",
                &["error: x is a cell, and a fn sees only its parameters: pass x to a snapshot"],
            ),
            (
                "(def t (merge (fn [a b] a) s t))",
                &["error: (def t (merge (fn [a b] a) s t)) would make a cycle: t -> t"],
            ),
        ],
    );
    assert_eq!(listing(&mut repl), before);
    assert_eq!(repl.live_nodes(), nodes);
    transcript(&mut repl, &[("(send s 5)", &["t = 5"])]);
}
