//! Nested expressions, of two kinds. A fn's body nests calls of values,
//! which run inside its one lift. A lift's cell can be a lift of its own,
//! which builds a plain cell under the binding, with no name and no switch.

mod common;

use common::{listing, transcript, with_manual_clock};
use portia_repl::Repl;

/// A ticking REPL whose `splash` is defined by `lines`, and what it prints
/// over 15 ticks.
fn splash_transcript(lines: &[&str], seed: Option<u64>) -> Vec<Vec<String>> {
    let (mut repl, ticks) = with_manual_clock();
    repl.set_shuffle_seed(seed);
    repl.run("(tick t-in 1000)");
    repl.run("(def t (hold t-in 0))");
    for line in lines {
        assert_eq!(repl.run(line), Vec::<String>::new(), "`{line}` printed");
    }
    let mut printed = vec![repl.run("(watch splash)")];
    for _ in 0..15 {
        ticks.fire();
        printed.push(repl.pump());
    }
    printed
}

#[test]
fn a_nested_definition_prints_what_the_hand_wired_one_does() {
    let nested = ["(def splash (lift (fn [t] (if (eq (mod t 7) 0) \"Splash\" \"\")) t))"];
    let wired = [
        "(def m7 (lift (fn [t] (mod t 7)) t))",
        "(def p7 (lift (fn [m7] (eq m7 0)) m7))",
        "(def splash (lift (fn [p7] (if p7 \"Splash\" \"\")) p7))",
    ];
    let lifted = ["(def splash (lift (fn [p] (if p \"Splash\" \"\")) \
         (lift (fn [m] (eq m 0)) (lift (fn [t] (mod t 7)) t))))"];
    for seed in [None, Some(1), Some(2), Some(3), Some(4)] {
        let printed = splash_transcript(&nested, seed);
        assert_eq!(printed, splash_transcript(&wired, seed));
        assert_eq!(printed, splash_transcript(&lifted, seed));
        assert_eq!(printed[7], ["splash = Splash"]);
        assert_eq!(printed[8], ["splash = "]);
        assert_eq!(printed[14], ["splash = Splash"]);
    }
}

#[test]
fn a_nested_lift_costs_its_cell_and_no_binding() {
    let mut repl = Repl::new();
    repl.run("(input a-in Int)");
    repl.run("(def a (hold a-in 1))");
    // A body of any depth is one lift and its function, and the four nodes
    // of `x`'s binding.
    let start = repl.live_nodes();
    repl.run("(def x (lift (fn [a] (add (mul a 2) 1)) a))");
    assert_eq!(repl.live_nodes(), start + 2 + 4);
    // A nested lift is a function and a lift more.
    let start = repl.live_nodes();
    repl.run("(def y (lift (fn [m] (add m 1)) (lift (fn [a] (mul a 2)) a)))");
    assert_eq!(repl.live_nodes(), start + 2 + 2 + 4);
    // By hand, the inner lift is a binding of its own: four nodes more.
    let start = repl.live_nodes();
    repl.run("(def m (lift (fn [a] (mul a 2)) a))");
    repl.run("(def z (lift (fn [m] (add m 1)) m))");
    assert_eq!(repl.live_nodes(), start + 2 + 2 + 4 + 4);
}

#[test]
fn a_nested_definition_left_behind_is_collected_whole() {
    let mut repl = Repl::new();
    // Each definition of `b` is lifts of lifts, so a redefinition leaves
    // inner cells behind as well as the one its binding read.
    for line in [
        "(input a-in Int)",
        "(def a (hold a-in 1))",
        "(def b (lift (fn [m] (add m 1)) (lift (fn [a] (mul a 3)) a)))",
        "(def c (lift (fn [b] (mul b 2)) b))",
    ] {
        repl.run(line);
    }
    repl.run("(watch c)");
    let nodes = repl.live_nodes();
    for i in 0..100 {
        let line = if i % 2 == 0 {
            "(def b (lift (fn [m] (sub m 1)) (lift (fn [n] (neg n)) (lift (fn [a] (neg a)) a))))"
        } else {
            "(def b (lift (fn [m] (add m 1)) (lift (fn [a] (mul a 3)) a)))"
        };
        assert_eq!(repl.run(line).len(), 1);
    }
    assert_eq!(repl.live_nodes(), nodes);
}

#[test]
fn a_check_inside_a_nested_call_names_that_call_and_touches_nothing() {
    let mut repl = Repl::new();
    for line in [
        "(input a-in Int)",
        "(def a (hold a-in 1))",
        "(def b (lift (fn [a] (add a 1)) a))",
        "(watch b)",
    ] {
        repl.run(line);
    }
    let before = listing(&mut repl);
    let nodes = repl.live_nodes();
    transcript(
        &mut repl,
        &[
            (
                "(def y (lift (fn [a] (add (eq a 1) 2)) a))",
                &["error: add takes Int as argument 1, and (eq a 1) is Bool"],
            ),
            (
                "(def y (lift (fn [p1] (add p1 1)) (frob a)))",
                &["error: no function named frob"],
            ),
            (
                "(def y (lift (fn [a] (add (add a) 1)) a))",
                &["error: add takes 2 arguments, not 1"],
            ),
            (
                "(def y (lift (fn [n] (add n 1)) (lift (fn [q] (neg q)) q)))",
                &["error: no binding named q"],
            ),
            (
                "(def y (lift (fn [a] (not (and (gt a 0) (add a 1)))) a))",
                &["error: and takes Bool as argument 2, and (add a 1) is Int"],
            ),
            (
                "(def y (lift (fn [a] (if (gt a 0) (add a 1) \"no\")) a))",
                &["error: if takes (Bool, Int, Int) or (Bool, Str, Str), \
                     and (gt a 0) (add a 1) \"no\" is (Bool, Int, Str)"],
            ),
            (
                "(def y (lift (fn [p1] (add p1 1)) ((add a 1))))",
                &["error: ((add a 1)) does not start with a function's name"],
            ),
            // A redefinition is checked the same way, and keeps its type.
            (
                "(def b (lift (fn [a] (add (eq a 1) 2)) a))",
                &["error: add takes Int as argument 1, and (eq a 1) is Bool"],
            ),
            (
                "(def b (lift (fn [a] (str (add a 1))) a))",
                &["error: b is Cell Int, and (lift (fn [a] (str (add a 1))) a) is Cell Str"],
            ),
        ],
    );
    assert_eq!(listing(&mut repl), before);
    assert_eq!(repl.live_nodes(), nodes);
    transcript(&mut repl, &[("(send a-in 2)", &["b = 3"])]);
}

#[test]
fn the_cycle_check_sees_a_binding_named_at_any_depth() {
    let mut repl = Repl::new();
    for line in [
        "(input a-in Int)",
        "(def a (hold a-in 1))",
        "(def x (lift (fn [a] (add a 1)) a))",
        "(def y (lift (fn [x] (mul x 2)) x))",
    ] {
        repl.run(line);
    }
    let nodes = repl.live_nodes();
    transcript(
        &mut repl,
        &[
            (
                "(def x (lift (fn [m] (add m 1)) (lift (fn [y] (mul y 2)) y)))",
                &[
                    "error: (def x (lift (fn [m] (add m 1)) (lift (fn [y] (mul y 2)) y))) would make a cycle: x -> y -> x",
                ],
            ),
            (
                "(def x (lift (fn [m] (neg m)) (lift (fn [n] (neg n)) (lift (fn [y] (neg y)) y))))",
                &[
                    "error: (def x (lift (fn [m] (neg m)) (lift (fn [n] (neg n)) (lift (fn [y] (neg y)) y)))) would make a cycle: x -> y -> x",
                ],
            ),
        ],
    );
    assert_eq!(repl.live_nodes(), nodes);
    // `y` reads `x` through a nested lift now, and the check still sees it.
    transcript(
        &mut repl,
        &[
            (
                "(def y (lift (fn [s] (mul s 2)) (lift (fn [x] (add x 0)) x)))",
                &[],
            ),
            (
                "(def x y)",
                &["error: (def x y) would make a cycle: x -> y -> x"],
            ),
        ],
    );
}

#[test]
fn graph_prints_a_nested_definition_back() {
    // A manual clock, so the tick starts no timer thread.
    let (mut repl, _ticks) = with_manual_clock();
    transcript(
        &mut repl,
        &[
            ("(tick t-in 1000)", &[]),
            ("(def t (hold t-in 0))", &[]),
            (
                "(def splash (lift (fn [t] (if (eq (mod t 7) 0) \"Splash\" \"\")) t))",
                &[],
            ),
            ("(def n (lift  (fn [t] (add (mul t 2)\t1))\tt))", &[]),
            (
                "(def times-two-plus-1 (lift (fn [t] (add (mul t 2) 1)) t))",
                &[],
            ),
        ],
    );
    assert_eq!(
        listing(&mut repl),
        [
            "t-in : Stream Int = (tick 1000)",
            "t : Cell Int = (hold t-in 0)",
            "splash : Cell Str = (lift (fn [t] (if (eq (mod t 7) 0) \"Splash\" \"\")) t)",
            "n : Cell Int = (lift (fn [t] (add (mul t 2) 1)) t)",
            "times-two-plus-1 : Cell Int = (lift (fn [t] (add (mul t 2) 1)) t)",
        ]
    );
}
