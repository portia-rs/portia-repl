//! `sample` and `default`: what a hold that's redefined does with its
//! state. Each reads a value once, when the hold is built, and neither is
//! something the hold depends on.

mod common;

use common::{TICK, listing, ticking, transcript, with_manual_clock};
use portia_repl::Repl;

#[test]
fn a_redefined_hold_keeps_its_state_resets_it_or_starts_anywhere() {
    let mut repl = Repl::new();
    transcript(
        &mut repl,
        &[
            ("(input s Int)", &[]),
            ("(input t Int)", &[]),
            ("(def c (hold s 1))", &[]),
            ("(watch c)", &["c = 1"]),
            ("(send s 5)", &["c = 5"]),
            // Kept. The switch steps to the new hold, so an equal value prints.
            ("(def c (hold t (sample c)))", &["c = 5"]),
            ("(send s 6)", &[]),
            ("(send t 7)", &["c = 7"]),
            ("(def c (hold s 2))", &["c = 2"]),
            ("(send s 8)", &["c = 8"]),
            // Reset.
            ("(def c (hold t (default c)))", &["c = 2"]),
            ("(send t 9)", &["c = 9"]),
            // A reset leaves the initial value where it was.
            ("(def c (hold t (default c)))", &["c = 2"]),
        ],
    );
}

#[test]
fn default_after_a_sample_is_the_value_sampled() {
    let mut repl = Repl::new();
    transcript(
        &mut repl,
        &[
            ("(input s Int)", &[]),
            ("(def c (hold s 0))", &[]),
            ("(watch c)", &["c = 0"]),
            ("(send s 5)", &["c = 5"]),
            ("(def c (hold s (sample c)))", &["c = 5"]),
            ("(send s 6)", &["c = 6"]),
            ("(def c (hold s (default c)))", &["c = 5"]),
        ],
    );
}

#[test]
fn a_hold_samples_another_cell_once_and_does_not_follow_it() {
    let mut repl = Repl::new();
    transcript(
        &mut repl,
        &[
            ("(input s Int)", &[]),
            ("(input t Int)", &[]),
            ("(def d (hold t 3))", &[]),
            ("(send t 4)", &[]),
            ("(def c (hold s (sample d)))", &[]),
            ("(def e (hold s (default d)))", &[]),
            ("(watch c)", &["c = 4"]),
            ("(watch e)", &["e = 3"]),
            ("(send t 5)", &[]),
            // Nor does its own initial value follow it.
            ("(def c (hold s (default c)))", &["c = 4"]),
        ],
    );
}

#[test]
fn any_cell_can_be_sampled() {
    let (mut repl, ticks) = with_manual_clock();
    ticking(
        &mut repl,
        &ticks,
        &[
            ("(input s Int)", &[]),
            ("(input x-in Int)", &[]),
            ("(def x (hold x-in 2))", &[]),
            ("(tick n-in 1000)", &[]),
            ("(def n (hold n-in 0))", &[]),
            ("(def y (lift (fn [a] (mul a 10)) x))", &[]),
            ("(def k 7)", &[]),
            (TICK, &[]),
            ("(def a (hold s (sample x)))", &[]),
            ("(def b (hold s (sample n)))", &[]),
            ("(def c (hold s (sample y)))", &[]),
            ("(def d (hold s (sample k)))", &[]),
            ("(watch a)", &["a = 2"]),
            ("(watch b)", &["b = 1"]),
            ("(watch c)", &["c = 20"]),
            ("(watch d)", &["d = 7"]),
        ],
    );
}

#[test]
fn sampling_what_depends_on_the_hold_makes_no_cycle() {
    let mut repl = Repl::new();
    transcript(
        &mut repl,
        &[
            ("(input s Int)", &[]),
            ("(def c (hold s 3))", &[]),
            ("(def y (lift (fn [a] (neg a)) c))", &[]),
            ("(watch y)", &["y = -3"]),
            // y's value before this line is the one it reads.
            ("(def c (hold s (sample y)))", &["y = 3"]),
            ("(send s 4)", &["y = -4"]),
        ],
    );
}

#[test]
fn a_hold_and_its_slot_sample_one_value_in_any_order() {
    // Two constructs read the sample, one for the hold and one for its slot.
    for seed in 0..32 {
        let mut repl = Repl::new();
        repl.set_shuffle_seed(Some(seed));
        transcript(
            &mut repl,
            &[
                ("(input s Int)", &[]),
                ("(def c (hold s 0))", &[]),
                ("(def y (lift (fn [a] (add a 1)) c))", &[]),
                ("(watch c)", &["c = 0"]),
                ("(send s 5)", &["c = 5"]),
                ("(def c (hold s (sample y)))", &["c = 6"]),
                ("(send s 9)", &["c = 9"]),
                ("(def c (hold s (default c)))", &["c = 6"]),
            ],
        );
    }
}

#[test]
fn a_rebuilt_hold_takes_no_more_nodes_than_the_old_one() {
    let mut repl = Repl::new();
    repl.run("(input s Int)");
    repl.run("(def c (hold s 0))");
    let nodes = repl.live_nodes();
    for line in [
        "(def c (hold s (sample c)))",
        "(def c (hold s (default c)))",
        "(def c (hold s (sample c)))",
    ] {
        assert!(repl.run(line).is_empty(), "{line} was refused");
        assert_eq!(repl.live_nodes(), nodes, "after {line}");
    }
}

#[test]
fn each_refusal_of_a_sample_or_a_default_touches_nothing() {
    const SAMPLE: &str =
        "error: sample reads a value once, so it can only be a hold's initial value";
    const DEFAULT: &str =
        "error: default reads a value once, so it can only be a hold's initial value";
    let mut repl = Repl::new();
    for line in [
        "(input s Int)",
        "(def x 0)",
        "(input w-in Str)",
        "(def w (hold w-in \"w\"))",
        "(def t s)",
        "(def c (hold s 0))",
        "(def y (lift (fn [a] a) c))",
        "(defgraph same [a] a)",
        "(watch c)",
    ] {
        repl.run(line);
    }
    let before = listing(&mut repl);
    let nodes = repl.live_nodes();
    transcript(
        &mut repl,
        &[
            // Nowhere but a hold's initial value.
            ("(def z (sample c))", &[SAMPLE]),
            ("(def z (default c))", &[DEFAULT]),
            ("(def z (lift (fn [a] a) (sample c)))", &[SAMPLE]),
            ("(def z (lift (fn [a] (sample a)) c))", &[SAMPLE]),
            ("(def z (same (default c)))", &[DEFAULT]),
            ("(defgraph now [a] (sample a))", &[SAMPLE]),
            ("(def z (hold (sample c) 0))", &[SAMPLE]),
            // A stream has no value, and only a hold has an initial one.
            (
                "(def z (hold s (sample t)))",
                &["error: t is a stream, and has no value to sample"],
            ),
            (
                "(def z (hold s (default t)))",
                &["error: t is not a hold, so it has no initial value"],
            ),
            (
                "(def z (hold s (default y)))",
                &["error: y is not a hold, so it has no initial value"],
            ),
            (
                "(def z (hold s (default x)))",
                &["error: x is not a hold, so it has no initial value"],
            ),
            // A new binding has nothing to sample yet.
            (
                "(def z (hold s (sample z)))",
                &["error: no binding named z"],
            ),
            (
                "(def z (hold s (default z)))",
                &["error: no binding named z"],
            ),
            (
                "(def c (hold s (sample w)))",
                &["error: s is Stream Int, and (sample w) is Str"],
            ),
            // One name, and nothing that would need building to be read.
            (
                "(def z (hold s (sample)))",
                &["error: sample takes the name of one binding"],
            ),
            (
                "(def z (hold s (sample c y)))",
                &["error: sample takes the name of one binding"],
            ),
            (
                "(def z (hold s (default 1)))",
                &["error: default takes the name of one binding"],
            ),
            (
                "(def z (hold s (sample (lift (fn [a] a) c))))",
                &["error: sample takes the name of one binding"],
            ),
            (
                "(def z (hold s (same c)))",
                &[
                    "error: (same c) is not an initial value: a hold starts at a literal, (sample cell) or (default hold)",
                ],
            ),
        ],
    );
    assert_eq!(listing(&mut repl), before);
    assert_eq!(repl.live_nodes(), nodes);
    transcript(&mut repl, &[("(send s 5)", &["c = 5"])]);
}

#[test]
fn a_hold_that_became_something_else_has_no_default() {
    let mut repl = Repl::new();
    transcript(
        &mut repl,
        &[
            ("(input s Int)", &[]),
            ("(def c (hold s 0))", &[]),
            ("(def c 4)", &[]),
            (
                "(def c (hold s (default c)))",
                &["error: c is not a hold, so it has no initial value"],
            ),
            ("(def c (hold s (sample c)))", &[]),
            ("(watch c)", &["c = 4"]),
        ],
    );
}
