//! Redefining a `defn`: every caller follows, through any number of other
//! `defn`s, and none is rebuilt, so what holds state keeps it.

mod common;

use common::{listing, transcript};
use portia_repl::Repl;

#[test]
fn a_redefinition_reaches_every_caller_at_once() {
    for seed in 0..16 {
        let mut repl = Repl::new();
        repl.set_shuffle_seed(Some(seed));
        transcript(
            &mut repl,
            &[
                ("(input s Int)", &[]),
                ("(def x (hold s 5))", &[]),
                ("(defn step [(a Int)] (add a 1))", &[]),
                ("(defn twice [(a Int)] (step (step a)))", &[]),
                // One calls it through `twice`, and one both ways.
                ("(def y (lift (fn [x] (twice x)) x))", &[]),
                ("(def z (lift (fn [x] (sub (twice x) (step x))) x))", &[]),
                ("(def k (lift (fn [x] (neg x)) x))", &[]),
                ("(watch y)", &["y = 7"]),
                ("(watch z)", &["z = 1"]),
                ("(watch k)", &["k = -5"]),
                // Each steps once, never with half of the change, and what
                // doesn't call it doesn't step.
                ("(defn step [(a Int)] (add a 10))", &["y = 25", "z = 10"]),
                ("(send s 1)", &["y = 21", "z = 10", "k = -1"]),
                ("(defn twice [(a Int)] (mul a 2))", &["y = 2", "z = -9"]),
            ],
        );
    }
}

#[test]
fn a_hold_keeps_its_state_when_what_feeds_it_is_redefined() {
    let mut repl = Repl::new();
    transcript(
        &mut repl,
        &[
            ("(input s Int)", &[]),
            ("(defn next [(e Int) (sum Int)] (add sum e))", &[]),
            (
                "(def sum (hold (snapshot (fn [e sum] (next e sum)) s sum) 0))",
                &[],
            ),
            ("(watch sum)", &["sum = 0"]),
            ("(send s 5)", &["sum = 5"]),
            // A stream has nothing to print until its next event.
            ("(defn next [(e Int) (sum Int)] (sub sum e))", &[]),
            ("(send s 1)", &["sum = 4"]),
        ],
    );
}

#[test]
fn a_redefinition_reaches_what_a_defgraph_built() {
    let mut repl = Repl::new();
    transcript(
        &mut repl,
        &[
            ("(defn mark [(w Str)] (cat w \"!\"))", &[]),
            ("(defgraph marked [w] (lift (fn [w] (mark w)) w))", &[]),
            ("(def y (marked \"hi\"))", &[]),
            ("(watch y)", &["y = hi!"]),
            ("(defn mark [(w Str)] (cat w \"?\"))", &["y = hi?"]),
            // And what it builds from now on.
            ("(def z (marked \"yo\"))", &[]),
            ("(watch z)", &["z = yo?"]),
        ],
    );
}

#[test]
fn a_redefinition_can_rename_its_parameters_and_change_what_it_calls() {
    let mut repl = Repl::new();
    transcript(
        &mut repl,
        &[
            ("(defn one [] 1)", &[]),
            ("(defn ten [] 10)", &[]),
            ("(defn up [(a Int)] (add a (one)))", &[]),
            ("(def y (lift (fn [x] (up x)) 5))", &[]),
            ("(watch y)", &["y = 6"]),
            ("(defn up [(n Int)] (add n (ten)))", &["y = 15"]),
            // It follows what it calls now, and not what it called before.
            ("(defn one [] 2)", &[]),
            ("(defn ten [] 20)", &["y = 25"]),
        ],
    );
    assert_eq!(repl.run("(help up)")[0], "(up n)");
    assert_eq!(
        listing(&mut repl)[2],
        "up : (Int) -> Int = (defn [(n Int)] (add n (ten)))"
    );
}

#[test]
fn a_function_left_behind_is_collected() {
    let mut repl = Repl::new();
    for line in [
        "(defn one [] 1)",
        "(defn up [(a Int)] (add a (one)))",
        "(def y (lift (fn [x] (up x)) 5))",
    ] {
        repl.run(line);
    }
    let nodes = repl.live_nodes();
    for _ in 0..20 {
        repl.run("(defn up [(a Int)] (add a (one)))");
        repl.run("(defn one [] 1)");
    }
    assert_eq!(repl.live_nodes(), nodes);
    // Without the call, there's no link.
    repl.run("(defn up [(a Int)] (add a 1))");
    assert_eq!(repl.live_nodes(), nodes - 1);
}

#[test]
fn each_refusal_of_a_redefinition_touches_nothing() {
    let mut repl = Repl::new();
    for line in [
        "(defn one [] 1)",
        "(defn two [] (add (one) (one)))",
        "(defn four [] (add (two) (two)))",
        "(defn up [(a Int)] (add a (four)))",
        "(def y (lift (fn [x] (up x)) 5))",
        "(watch y)",
    ] {
        repl.run(line);
    }
    let before = listing(&mut repl);
    let nodes = repl.live_nodes();
    transcript(
        &mut repl,
        &[
            // Its callers were checked against its type.
            (
                "(defn up [(a Str)] 1)",
                &["error: up is (Int) -> Int, and 1 makes it (Str) -> Int"],
            ),
            (
                "(defn up [] 1)",
                &["error: up takes 1 parameter, and a redefinition can't make that 0"],
            ),
            (
                "(defn up [(a Int)] (str a))",
                &["error: up is (Int) -> Int, and (str a) makes it (Int) -> Str"],
            ),
            // No recursion, however far round.
            (
                "(defn up [(a Int)] (up a))",
                &["error: up can't call itself: up -> up"],
            ),
            (
                "(defn one [] (two))",
                &["error: one can't call itself: one -> two -> one"],
            ),
            (
                "(defn one [] (up 1))",
                &["error: one can't call itself: one -> up -> four -> two -> one"],
            ),
            // The checks before it still come first.
            (
                "(defn up [(a Int)] (add a b))",
                &["error: up has no parameter named b"],
            ),
        ],
    );
    assert_eq!(listing(&mut repl), before);
    assert_eq!(repl.live_nodes(), nodes);
    transcript(&mut repl, &[("(defn one [] 2)", &["y = 13"])]);
}
