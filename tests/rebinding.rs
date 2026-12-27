//! Step 3: rebinding. `def` on an existing name swaps the binding's
//! definition through its switch, and dependents follow without a new
//! `watch`; check 3 refuses a cycle and check 4 a change of type.

mod common;

use common::{listing, transcript};
use portia_repl::Repl;

fn repl(lines: &[&str]) -> Repl {
    let mut repl = Repl::new();
    for line in lines {
        assert_eq!(repl.run(line), Vec::<String>::new(), "`{line}` printed");
    }
    repl
}

#[test]
fn a_redefinition_reaches_watched_dependents_without_a_new_watch() {
    let mut repl = repl(&[
        "(input a-in Int)",
        "(def a (hold a-in 1))",
        "(def b (lift (fn [a] (add a a)) a))",
        "(def c (lift (fn [a b] (mul a b)) a b))",
    ]);
    transcript(
        &mut repl,
        &[
            ("(watch c)", &["c = 2"]),
            // The switch steps at the redefinition, so `c` does too.
            ("(def b (lift (fn [a] (mul a a)) a))", &["c = 1"]),
            ("(send a-in 3)", &["c = 27"]),
            ("(def b 10)", &["c = 30"]),
            ("(send a-in 4)", &["c = 40"]),
        ],
    );
    assert_eq!(
        listing(&mut repl),
        [
            "a-in : Stream Int = (input Int)",
            "a : Cell Int = (hold a-in 1)",
            "b : Cell Int = 10",
            "c : Cell Int = (lift (fn [a b] (mul a b)) a b)"
        ]
    );
}

#[test]
fn a_watched_binding_redefined_prints_its_new_value() {
    let mut repl = repl(&[
        "(input a-in Int)",
        "(def a (hold a-in 4))",
        "(def b (lift (fn [a] (add a 1)) a))",
        "(def d b)",
    ]);
    transcript(
        &mut repl,
        &[
            ("(watch b)", &["b = 5"]),
            ("(watch d)", &["d = 5"]),
            ("(def b (lift (fn [a] (neg a)) a))", &["b = -4", "d = -4"]),
            ("(send a-in 5)", &["b = -5", "d = -5"]),
        ],
    );
}

#[test]
fn a_redefinition_to_an_equal_value_is_still_a_step() {
    // A switch steps whenever it moves, to an equal value too, and a step
    // to an equal value is a step (RFD 2): the watch prints it again.
    let mut repl = repl(&[
        "(input a-in Int)",
        "(def a (hold a-in 2))",
        "(def b (lift (fn [a] (add a a)) a))",
        "(def c (lift (fn [a b] (mul a b)) a b))",
    ]);
    transcript(
        &mut repl,
        &[
            ("(watch c)", &["c = 8"]),
            ("(def b (lift (fn [a] (mul a a)) a))", &["c = 8"]),
            ("(def b (lift (fn [a] (mul a a)) a))", &["c = 8"]),
        ],
    );
}

#[test]
fn a_cycle_creating_redefinition_is_rejected_and_leaves_the_graph_unchanged() {
    let mut repl = repl(&[
        "(input a-in Int)",
        "(def a (hold a-in 1))",
        "(def x (lift (fn [a] (add a 1)) a))",
        "(def y (lift (fn [x] (add x 1)) x))",
        "(def z y)",
    ]);
    repl.run("(watch z)");
    let before = listing(&mut repl);
    let nodes = repl.live_nodes();
    transcript(
        &mut repl,
        &[
            (
                "(def x (lift (fn [x] (add x 1)) x))",
                &["error: (def x (lift (fn [x] (add x 1)) x)) would make a cycle: x -> x"],
            ),
            (
                "(def x (lift (fn [z] (add z 1)) z))",
                &[
                    "error: (def x (lift (fn [z] (add z 1)) z)) would make a cycle: x -> z -> y -> x",
                ],
            ),
            (
                "(def x z)",
                &["error: (def x z) would make a cycle: x -> z -> y -> x"],
            ),
        ],
    );
    assert_eq!(listing(&mut repl), before);
    assert_eq!(repl.live_nodes(), nodes);
    transcript(&mut repl, &[("(send a-in 5)", &["z = 7"])]);
}

#[test]
fn the_cycle_check_reads_the_definitions_bindings_have_now() {
    let mut repl = repl(&[
        "(input a-in Int)",
        "(def a (hold a-in 1))",
        "(def x (lift (fn [a] (add a 1)) a))",
        "(def y (lift (fn [x] (add x 1)) x))",
    ]);
    repl.run("(watch y)");
    transcript(
        &mut repl,
        &[
            (
                "(def x (lift (fn [y] (add y 1)) y))",
                &["error: (def x (lift (fn [y] (add y 1)) y)) would make a cycle: x -> y -> x"],
            ),
            // Once `y` no longer reads `x`, `x` may read `y`.
            ("(def y (lift (fn [a] (add a 10)) a))", &["y = 11"]),
            ("(def x (lift (fn [y] (add y 1)) y))", &[]),
            ("(def y (lift (fn [a] (mul a 2)) a))", &["y = 2"]),
        ],
    );
}

#[test]
fn a_type_changing_redefinition_is_rejected_and_leaves_the_graph_unchanged() {
    let mut repl = repl(&[
        "(input a-in Int)",
        "(def a (hold a-in 1))",
        "(input p-in Bool)",
        "(def p (hold p-in true))",
        "(def b (lift (fn [a] (add a 1)) a))",
        "(def c (lift (fn [b] (mul b 2)) b))",
    ]);
    repl.run("(watch c)");
    let before = listing(&mut repl);
    let nodes = repl.live_nodes();
    transcript(
        &mut repl,
        &[
            (
                "(def b (lift (fn [a] (eq a 1)) a))",
                &["error: b is Cell Int, and (lift (fn [a] (eq a 1)) a) is Cell Bool"],
            ),
            ("(def b p)", &["error: b is Cell Int, and p is Cell Bool"]),
            (
                "(def b true)",
                &["error: b is Cell Int, and true is Cell Bool"],
            ),
            // The checks before it still come first.
            (
                "(def b (lift (fn [a p] (and a p)) a p))",
                &["error: and takes Bool as argument 1, and a is Int"],
            ),
        ],
    );
    assert_eq!(listing(&mut repl), before);
    assert_eq!(repl.live_nodes(), nodes);
    transcript(&mut repl, &[("(send a-in 2)", &["c = 6"])]);
}

#[test]
fn an_input_is_not_redefined() {
    let mut repl = repl(&["(input a Int)"]);
    transcript(
        &mut repl,
        &[(
            "(def a 5)",
            &["error: a is an input, and an input cannot be redefined"],
        )],
    );
}

#[test]
fn a_binding_costs_four_nodes_besides_its_definition() {
    let mut repl = repl(&["(input a-in Int)", "(def a (hold a-in 1))"]);
    let start = repl.live_nodes();
    repl.run("(def k 5)"); // a constant
    assert_eq!(repl.live_nodes(), start + 1 + 4);
    repl.run("(def j a)"); // an alias builds nothing
    assert_eq!(repl.live_nodes(), start + 5 + 4);
    repl.run("(def s (lift (fn [a k] (add a k)) a k))"); // a function and a lift
    assert_eq!(repl.live_nodes(), start + 9 + 2 + 4);
    // A literal in the body is part of the function, and costs nothing.
    repl.run("(def t (lift (fn [a] (add a 1)) a))");
    assert_eq!(repl.live_nodes(), start + 15 + 2 + 4);
    // A literal passed as a cell is a constant of its own.
    repl.run("(def u (lift (fn [a n] (add a n)) a 1))");
    assert_eq!(repl.live_nodes(), start + 21 + 1 + 2 + 4);
}

#[test]
fn a_definition_left_behind_is_collected() {
    let mut repl = repl(&[
        "(input a-in Int)",
        "(def a (hold a-in 1))",
        "(def b (lift (fn [a] (add a 1)) a))",
        "(def c (lift (fn [b] (mul b 2)) b))",
    ]);
    repl.run("(watch c)");
    let nodes = repl.live_nodes();
    for i in 0..100 {
        let line = if i % 2 == 0 {
            "(def b (lift (fn [a] (mul a 3)) a))"
        } else {
            "(def b (lift (fn [a] (add a 1)) a))"
        };
        assert_eq!(repl.run(line).len(), 1);
    }
    assert_eq!(repl.live_nodes(), nodes);
    // An alias left behind frees nothing: what it named is another
    // binding's, and the namespace keeps that alive.
    repl.run("(def b a)");
    assert_eq!(repl.live_nodes(), nodes - 2);
    repl.run("(def b (lift (fn [a] (add a 1)) a))");
    assert_eq!(repl.live_nodes(), nodes);
}
