//! Step 2: a static REPL. `input`, `def` of new names, `send`, `watch` and
//! `graph`, and the first three checks of `def`.

mod common;

use common::{listing, transcript};
use portia_repl::Repl;

#[test]
fn a_diamond_prints_one_correct_update_per_send() {
    let mut repl = Repl::new();
    transcript(
        &mut repl,
        &[
            ("(input a-in Int)", &[]),
            ("(def a (hold a-in 1))", &[]),
            ("(def b (lift (fn [a] (add a a)) a))", &[]),
            ("(def c (lift (fn [a b] (mul a b)) a b))", &[]),
            ("(watch c)", &["c = 2"]),
            ("(send a-in 2)", &["c = 8"]),
            ("(send a-in 3)", &["c = 18"]),
            ("(send a-in -1)", &["c = 2"]),
        ],
    );
}

#[test]
fn an_ill_typed_def_is_rejected_and_leaves_the_graph_unchanged() {
    let mut repl = Repl::new();
    for line in [
        "(input a-in Int)",
        "(def a (hold a-in 1))",
        "(def b (lift (fn [a] (add a a)) a))",
        "(def c (lift (fn [a b] (mul a b)) a b))",
        "(watch c)",
    ] {
        repl.run(line);
    }
    let before = listing(&mut repl);
    let nodes = repl.live_nodes();
    transcript(
        &mut repl,
        &[(
            "(def d (lift (fn [a] (add a true)) a))",
            &["error: add takes Int as argument 2, and true is Bool"],
        )],
    );
    assert_eq!(listing(&mut repl), before);
    assert_eq!(repl.live_nodes(), nodes);
    transcript(
        &mut repl,
        &[
            ("(watch d)", &["error: no binding named d"]),
            ("(send a-in 2)", &["c = 8"]),
        ],
    );
}

#[test]
fn each_check_rejects_before_the_graph_is_touched() {
    let mut repl = Repl::new();
    for line in [
        "(input a-in Int)",
        "(def a (hold a-in 1))",
        "(input p-in Bool)",
        "(def p (hold p-in true))",
    ] {
        repl.run(line);
    }
    let nodes = repl.live_nodes();
    transcript(
        &mut repl,
        &[
            // 1: the function exists and the argument count is its arity.
            ("(def x (frob a))", &["error: no function named frob"]),
            (
                "(def x (lift (fn [a] (add a)) a))",
                &["error: add takes 2 arguments, not 1"],
            ),
            (
                "(def x (lift (fn [p] (not p p)) p))",
                &["error: not takes 1 arguments, not 2"],
            ),
            // 2: each argument's type is the signature's.
            (
                "(def x (lift (fn [a] (if a a a)) a))",
                &[
                    "error: if takes (Bool, Int, Int) or (Bool, Str, Str), and a a a is (Int, Int, Int)",
                ],
            ),
            (
                "(def x (lift (fn [p] (and p 3)) p))",
                &["error: and takes Bool as argument 2, and 3 is Int"],
            ),
            // 3: no cycle. A new name is not bound until its definition
            // is, so the only cycle it could make is through itself.
            (
                "(def x (lift (fn [x] (add x 1)) x))",
                &["error: no binding named x"],
            ),
            // Names: an argument names a binding, a new name is fresh.
            (
                "(def x (lift (fn [a q] (add a q)) a q))",
                &["error: no binding named q"],
            ),
            (
                "(def a-in (lift (fn [a] (add a 1)) a))",
                &["error: a-in is an input, and an input cannot be redefined"],
            ),
            (
                "(def 3 (lift (fn [a] (add a 1)) a))",
                &["error: 3 cannot be a name"],
            ),
            (
                "(def -x (lift (fn [a] (add a 1)) a))",
                &["error: -x cannot be a name"],
            ),
            ("(def x [a])", &["error: [a] is not an expression"]),
            (
                "(def x (lift (fn [p1] (add p1 1)) [a]))",
                &["error: [a] is not an expression"],
            ),
            ("(def true p)", &["error: true cannot be a name"]),
            ("(input a Int)", &["error: a is already bound"]),
            (
                "(input z nope)",
                &["error: nope is not a type: an input is a stream of Int, Bool or Str"],
            ),
            // An input used to be a cell, with a literal for its type.
            (
                "(input z 0)",
                &["error: 0 is not a type: an input is a stream of Int, Bool or Str"],
            ),
        ],
    );
    assert_eq!(repl.live_nodes(), nodes);
    assert_eq!(
        listing(&mut repl),
        [
            "a-in : Stream Int = (input Int)",
            "a : Cell Int = (hold a-in 1)",
            "p-in : Stream Bool = (input Bool)",
            "p : Cell Bool = (hold p-in true)"
        ]
    );
}

#[test]
fn send_is_checked_against_the_input_s_type() {
    let mut repl = Repl::new();
    transcript(
        &mut repl,
        &[
            ("(input a-in Int)", &[]),
            ("(def a (hold a-in 5))", &[]),
            ("(def b (lift (fn [a] (neg a)) a))", &[]),
            ("(watch b)", &["b = -5"]),
            (
                "(send a-in true)",
                &["error: a-in is Stream Int, and true is Bool"],
            ),
            ("(send b 4)", &["error: b is not an input"]),
            ("(send a 4)", &["error: a is not an input"]),
            ("(send q 4)", &["error: no binding named q"]),
            ("(send a-in 4)", &["b = -4"]),
        ],
    );
}

#[test]
fn every_function_in_the_registry_computes_what_it_says() {
    let mut repl = Repl::new();
    let lines = [
        "(input x-in Int)",
        "(def x (hold x-in 7))",
        "(input y-in Int)",
        "(def y (hold y-in 3))",
        "(input p-in Bool)",
        "(def p (hold p-in true))",
        "(input q-in Bool)",
        "(def q (hold q-in false))",
    ];
    let defs = [
        ("add", "add x y", "10"),
        ("sub", "sub x y", "4"),
        ("mul", "mul x y", "21"),
        ("quot", "div x y", "2"),
        ("negdiv", "div -7 y", "-3"),
        ("zerodiv", "div x 0", "0"),
        (
            "wrapdiv",
            "div -9223372036854775808 -1",
            "-9223372036854775808",
        ),
        ("rem", "mod x y", "1"),
        ("negmod", "mod -7 y", "2"),
        ("zeromod", "mod x 0", "0"),
        ("negx", "neg x", "-7"),
        ("same", "eq x y", "false"),
        ("more", "gt x y", "true"),
        ("both", "and p q", "false"),
        ("either", "or p q", "true"),
        ("nay", "not p", "false"),
        ("pick", "if p x y", "7"),
        ("wrap", "add 9223372036854775807 1", "-9223372036854775808"),
    ];
    for line in lines {
        repl.run(line);
    }
    // Each is a lift over all four cells, whichever its body reads.
    for (name, def, value) in defs {
        assert_eq!(
            repl.run(&format!(
                "(def {name} (lift (fn [x y p q] ({def})) x y p q))"
            )),
            Vec::<String>::new()
        );
        assert_eq!(
            repl.run(&format!("(watch {name})")),
            [format!("{name} = {value}")]
        );
    }
}

#[test]
fn an_alias_follows_its_binding() {
    let mut repl = Repl::new();
    transcript(
        &mut repl,
        &[
            ("(input a-in Int)", &[]),
            ("(def a (hold a-in 1))", &[]),
            ("(def b a)", &[]),
            ("(def k 5)", &[]),
            ("(watch b)", &["b = 1"]),
            ("(watch k)", &["k = 5"]),
            ("(watch k)", &["error: already watching k"]),
            ("(send a-in 2)", &["b = 2"]),
        ],
    );
    assert_eq!(
        listing(&mut repl),
        [
            "a-in : Stream Int = (input Int)",
            "a : Cell Int = (hold a-in 1)",
            "b : Cell Int = a",
            "k : Cell Int = 5"
        ]
    );
}

#[test]
fn comments_and_blank_lines_print_nothing_and_nonsense_is_an_error() {
    let mut repl = Repl::new();
    transcript(
        &mut repl,
        &[
            ("", &[]),
            ("   ", &[]),
            ("; a comment", &[]),
            ("(graph) ; a comment after a command", &[]),
            (
                "frobnicate",
                &["error: cannot read `frobnicate`: a command is a list, such as `(help)`"],
            ),
            (
                "()",
                &["error: cannot read `()`: a command is a list, such as `(help)`"],
            ),
            (
                "(frob)",
                &["error: no command named frob; `(help commands)` lists them"],
            ),
            (
                "(def y)",
                &["error: def takes 2 arguments, not 1: (def name expr)"],
            ),
            (
                "(def y 1 2)",
                &["error: def takes 2 arguments, not 3: (def name expr)"],
            ),
            (
                "(graph 1)",
                &["error: graph takes 0 arguments, not 1: (graph)"],
            ),
            ("(def y (add 1 2)", &["error: a ( is not closed"]),
            (
                "(watch y) (watch y)",
                &["error: more than one form on the line, after (watch y)"],
            ),
            (
                "(def y ())",
                &["error: () does not start with a function's name"],
            ),
            (
                "(def y (1 2))",
                &["error: (1 2) does not start with a function's name"],
            ),
        ],
    );
}

#[test]
fn div_and_mod_put_a_back_together() {
    let mut repl = Repl::new();
    for line in [
        "(input a-in Int)",
        "(def a (hold a-in 0))",
        "(input n-in Int)",
        "(def n (hold n-in 1))",
        "(def back (lift (fn [n a] (add (mul n (div a n)) (mod a n))) n a))",
        "(def same (lift (fn [back a] (eq back a)) back a))",
        "(def rem-ok (lift (fn [a n] (not (gt 0 (mod a n)))) a n))",
        "(def ok (lift (fn [same rem-ok] (and same rem-ok)) same rem-ok))",
    ] {
        assert_eq!(repl.run(line), Vec::<String>::new(), "`{line}` printed");
    }
    assert_eq!(repl.run("(watch ok)"), ["ok = true"]);
    for n in [-3, -2, -1, 1, 2, 3] {
        repl.run(&format!("(send n-in {n})"));
        for a in -10..=10 {
            let printed = repl.run(&format!("(send a-in {a})"));
            assert_eq!(printed, ["ok = true"], "a = {a}, n = {n}");
        }
    }
}

#[test]
fn unwatch_stops_one_watch_and_leaves_the_binding() {
    let mut repl = Repl::new();
    transcript(
        &mut repl,
        &[
            ("(input a-in Int)", &[]),
            ("(def a (hold a-in 1))", &[]),
            ("(def b (lift (fn [a] (add a 1)) a))", &[]),
            ("(watch a)", &["a = 1"]),
            ("(watch b)", &["b = 2"]),
            ("(unwatch b)", &[]),
            ("(send a-in 2)", &["a = 2"]),
            ("(unwatch b)", &["error: not watching b"]),
            ("(unwatch q)", &["error: no binding named q"]),
            ("(watch b)", &["b = 3"]),
            ("(send a-in 3)", &["a = 3", "b = 4"]),
            ("(unwatch a)", &[]),
            ("(unwatch b)", &[]),
            ("(send a-in 4)", &[]),
            // The bindings are still there, and still compute.
            ("(def b (lift (fn [a] (mul a 10)) a))", &[]),
            ("(watch b)", &["b = 40"]),
        ],
    );
}
