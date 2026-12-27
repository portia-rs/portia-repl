//! A function by name, in a combinator's function slot: a `defn`, whose own
//! cell the slot then is, or one from the registry.

mod common;

use common::{TICK, listing, ticking, transcript, with_manual_clock};
use portia_repl::Repl;

#[test]
fn a_defn_goes_by_name_in_every_combinator() {
    let mut repl = Repl::new();
    transcript(
        &mut repl,
        &[
            ("(input s Int)", &[]),
            ("(defn double [a] (mul a 2))", &[]),
            ("(defn small [a most] (gt most a))", &[]),
            ("(defn sum [a b] (add a b))", &[]),
            ("(def m (map double s))", &[]),
            ("(def f (filter small s 10))", &[]),
            ("(def both (merge sum m f))", &[]),
            ("(def total (hold (snapshot sum both total) 0))", &[]),
            ("(def y (lift double total))", &[]),
            ("(watch total)", &["total = 0"]),
            ("(watch y)", &["y = 0"]),
            ("(send s 1)", &["total = 3", "y = 6"]),
            ("(send s 20)", &["total = 43", "y = 86"]),
            // They follow it, and the hold keeps its state.
            ("(defn double [a] (mul a 3))", &["y = 129"]),
            ("(send s 20)", &["total = 103", "y = 309"]),
        ],
    );
}

#[test]
fn a_registry_function_goes_by_name_with_the_signature_its_arguments_have() {
    let mut repl = Repl::new();
    transcript(
        &mut repl,
        &[
            ("(input s Int)", &[]),
            ("(input w Str)", &[]),
            ("(def x (hold s 3))", &[]),
            ("(def y (lift add x 1))", &[]),
            ("(def n (lift eq x 3))", &[]),
            ("(def t (lift eq \"a\" \"a\"))", &[]),
            ("(def z (lift if n \"three\" \"not\"))", &[]),
            ("(def sum (hold (snapshot add s sum) 0))", &[]),
            ("(def log (hold (snapshot cat w log) \"\"))", &[]),
            ("(def m (merge add s (map neg s)))", &[]),
            ("(watch y)", &["y = 4"]),
            ("(watch t)", &["t = true"]),
            ("(watch z)", &["z = three"]),
            ("(watch sum)", &["sum = 0"]),
            ("(watch log)", &["log = "]),
            ("(watch m)", &[]),
            ("(send s 5)", &["y = 6", "z = not", "sum = 5", "m = 0"]),
            ("(send w \"a\")", &["log = a"]),
            ("(send w \"b\")", &["log = ba"]),
        ],
    );
}

#[test]
fn a_defgraph_s_body_can_name_one() {
    let mut repl = Repl::new();
    transcript(
        &mut repl,
        &[
            ("(defn mark [w] (cat w \"!\"))", &[]),
            ("(defgraph marked [w] (lift mark w))", &[]),
            ("(def y (marked \"hi\"))", &[]),
            ("(watch y)", &["y = hi!"]),
            ("(defn mark [w] (cat w \"?\"))", &["y = hi?"]),
        ],
    );
}

#[test]
fn a_defn_by_name_costs_no_function_node() {
    let mut repl = Repl::new();
    repl.run("(def x 1)");
    repl.run("(defn up [a] (add a 1))");
    let mut last = repl.live_nodes();
    let mut added = |line: &str| {
        assert!(repl.run(line).is_empty(), "{line} was refused");
        let now = repl.live_nodes();
        let added = now - last;
        last = now;
        added
    };
    // The lift, and the binding's four. The slot is the defn's own cell.
    assert_eq!(added("(def a (lift up x))"), 1 + 4);
    // In a fn, there's the fn and its link too.
    assert_eq!(added("(def b (lift (fn [x] (up x)) x))"), 3 + 4);
    // A registry function has no cell, so it takes one, as a fn does.
    assert_eq!(added("(def c (lift neg x))"), 2 + 4);
}

/// The demo, `fizzbuzz.portia`, with a defn for the words.
#[test]
fn fizzbuzz_is_one_defn_lifted_three_times() {
    let (mut repl, ticks) = with_manual_clock();
    ticking(
        &mut repl,
        &ticks,
        &[
            ("(input in Int)", &[]),
            ("(tick t 1000)", &[]),
            ("(def x (hold in 1))", &[]),
            (
                "(defn word-for-mod-n [x n word] (if (eq (mod x n) 0) word \"\"))",
                &[],
            ),
            ("(def fizz (lift word-for-mod-n x 3 \"Fizz\"))", &[]),
            ("(def buzz (lift word-for-mod-n x 5 \"Buzz\"))", &[]),
            ("(def words (lift cat fizz buzz))", &[]),
            (
                "(def out (lift (fn [words x] (if (eq words \"\") (str x) words)) words x))",
                &[],
            ),
            ("(watch out)", &["out = 1"]),
            ("(send in 15)", &["out = FizzBuzz"]),
            ("(def x (hold t 0))", &["out = FizzBuzz"]),
            (TICK, &["out = 1"]),
            (TICK, &["out = 2"]),
            (TICK, &["out = Fizz"]),
            // One change to the defn, and both words follow it.
            (
                "(defn word-for-mod-n [x n word] (if (eq (mod x n) 0) (cat word \"!\") \"\"))",
                &["out = Fizz!"],
            ),
            (TICK, &["out = 4"]),
            (TICK, &["out = Buzz!"]),
        ],
    );
}

#[test]
fn each_refusal_of_a_name_touches_nothing() {
    let mut repl = Repl::new();
    for line in [
        "(input s Int)",
        "(def x (hold s 1))",
        "(def w \"w\")",
        "(defn word [x n w] (if (eq (mod x n) 0) w \"\"))",
        "(defgraph same [a] a)",
        "(def y (lift word x 3 \"Fizz\"))",
        "(watch y)",
    ] {
        repl.run(line);
    }
    let before = listing(&mut repl);
    let nodes = repl.live_nodes();
    transcript(
        &mut repl,
        &[
            // It has to be a function's.
            ("(def z (lift q x))", &["error: no function named q"]),
            (
                "(def z (lift x x))",
                &[
                    "error: x is a cell: a lift takes (fn [param ...] expr), or the name of a function",
                ],
            ),
            (
                "(def z (lift same x))",
                &[
                    "error: same is a defgraph: a lift takes (fn [param ...] expr), or the name of a function",
                ],
            ),
            (
                "(def z (lift 3 x))",
                &[
                    "error: 3 is not a function: a lift takes (fn [param ...] expr), or the name of a function",
                ],
            ),
            // With a parameter for each argument, of its type.
            (
                "(def z (lift word x 3))",
                &["error: word takes 3 parameters, and the lift passes it 2 cells"],
            ),
            (
                "(def z (snapshot add s x x))",
                &["error: add takes 2 parameters, and the snapshot passes it 1 event and 2 cells"],
            ),
            (
                "(def z (lift word x w \"Fizz\"))",
                &["error: word takes Int as argument 2, and w is Str"],
            ),
            (
                "(def z (lift eq x w))",
                &["error: eq takes (Int, Int) or (Str, Str), and x w is (Int, Str)"],
            ),
            // And a result the combinator can take.
            (
                "(def z (filter neg s))",
                &["error: neg gives Int, and this filter's function has to give Bool"],
            ),
            (
                "(def z (merge eq s s))",
                &["error: eq gives Bool, and this merge's function has to give Int"],
            ),
        ],
    );
    assert_eq!(listing(&mut repl), before);
    assert_eq!(repl.live_nodes(), nodes);
    transcript(&mut repl, &[("(send s 3)", &["y = Fizz"])]);
}
