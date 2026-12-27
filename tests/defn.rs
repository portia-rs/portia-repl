//! `defn`: a named function of values, which any `fn` or other `defn` can
//! call. It's in a cell of its own, and each caller links it in, so a
//! redefinition reaches them all and rebuilds none.

mod common;

use common::{listing, transcript};
use portia_repl::Repl;

const WORD: &str = "(defn word [(x Int) (n Int) (w Str)] (if (eq (mod x n) 0) w \"\"))";

#[test]
fn a_fn_calls_a_defn() {
    let mut repl = Repl::new();
    transcript(
        &mut repl,
        &[
            ("(input s Int)", &[]),
            ("(def x (hold s 1))", &[]),
            (WORD, &[]),
            (
                "(def words (lift (fn [x] (cat (word x 3 \"Fizz\") (word x 5 \"Buzz\"))) x))",
                &[],
            ),
            ("(watch words)", &["words = "]),
            ("(send s 3)", &["words = Fizz"]),
            ("(send s 10)", &["words = Buzz"]),
            ("(send s 15)", &["words = FizzBuzz"]),
        ],
    );
}

#[test]
fn every_combinator_s_fn_can_call_one() {
    let mut repl = Repl::new();
    transcript(
        &mut repl,
        &[
            ("(input s Int)", &[]),
            ("(defn double [(a Int)] (mul a 2))", &[]),
            ("(defn small [(a Int)] (gt 10 a))", &[]),
            ("(defn sum [(a Int) (b Int)] (add a b))", &[]),
            ("(def m (map (fn [e] (double e)) s))", &[]),
            ("(def f (filter (fn [e] (small e)) s))", &[]),
            ("(def both (merge (fn [a b] (sum a b)) m f))", &[]),
            (
                "(def total (hold (snapshot (fn [e total] (sum e total)) both total) 0))",
                &[],
            ),
            ("(watch total)", &["total = 0"]),
            // 2 and 1, then only 40.
            ("(send s 1)", &["total = 3"]),
            ("(send s 20)", &["total = 43"]),
        ],
    );
}

#[test]
fn defns_call_defns() {
    let mut repl = Repl::new();
    transcript(
        &mut repl,
        &[
            ("(defn one [] 1)", &[]),
            ("(defn next [(a Int)] (add a (one)))", &[]),
            // Two callees, called out of order and more than once.
            (
                "(defn third [(a Int)] (next (next (add (next a) (sub (one) (one))))))",
                &[],
            ),
            ("(def y (lift (fn [a] (sub (third a) (one))) 10))", &[]),
            ("(watch y)", &["y = 12"]),
        ],
    );
}

#[test]
fn a_fn_calls_any_number_of_defns() {
    // More than the six cells one of Portia's lifts takes.
    let mut repl = Repl::new();
    for i in 0..10 {
        repl.run(&format!("(defn f{i} [(s Str)] (cat s \"{i}\"))"));
    }
    let body = (0..10).fold("s".to_string(), |body, i| format!("(f{i} {body})"));
    transcript(
        &mut repl,
        &[
            (&format!("(def y (lift (fn [s] {body}) \"\"))"), &[]),
            ("(watch y)", &["y = 0123456789"]),
        ],
    );
}

#[test]
fn a_defgraph_s_fns_call_defns() {
    let mut repl = Repl::new();
    transcript(
        &mut repl,
        &[
            (WORD, &[]),
            (
                "(defgraph fizz [x] (lift (fn [x] (word x 3 \"Fizz\")) x))",
                &[],
            ),
            ("(def y (fizz 9))", &[]),
            ("(watch y)", &["y = Fizz"]),
        ],
    );
}

#[test]
fn a_parameter_may_share_a_defn_s_name() {
    let mut repl = Repl::new();
    transcript(
        &mut repl,
        &[
            ("(defn twice [(a Int)] (mul a 2))", &[]),
            // At the head of a list it's the function, and elsewhere the parameter.
            ("(def y (lift (fn [twice] (twice twice)) 4))", &[]),
            ("(watch y)", &["y = 8"]),
        ],
    );
}

#[test]
fn graph_and_help_show_a_defn_with_its_type() {
    let mut repl = Repl::new();
    repl.run("(def k 1)");
    repl.run(WORD);
    repl.run("(defgraph same [a] a)");
    assert_eq!(
        listing(&mut repl),
        [
            "(defgraph same [a] a)",
            "word : (Int, Int, Str) -> Str = (defn [(x Int) (n Int) (w Str)] (if (eq (mod x n) 0) w \"\"))",
            "k : Cell Int = 1",
        ]
    );
    assert_eq!(
        repl.run("(help word)"),
        [
            "(word x n w)",
            "    (Int, Int, Str) -> Str",
            "",
            &format!("    {WORD}"),
        ]
    );
    let fns = repl.run("(help fns)");
    assert_eq!(
        fns[fns.len() - 4..],
        [
            "",
            "(word x n w)   (Int, Int, Str) -> Str",
            "",
            "(same a)   defgraph",
        ]
    );
}

#[test]
fn a_defn_is_five_nodes_and_each_caller_s_link_one() {
    let mut repl = Repl::new();
    let mut last = repl.live_nodes();
    let mut added = |line: &str| {
        assert!(repl.run(line).is_empty(), "{line} was refused");
        let now = repl.live_nodes();
        let added = now - last;
        last = now;
        added
    };
    // Its function, and a binding's four.
    assert_eq!(added("(defn one [] 1)"), 1 + 4);
    assert_eq!(added("(defn two [] 2)"), 1 + 4);
    // And a link to each defn it calls, however often it calls it.
    assert_eq!(added("(defn three [] (add (one) (two)))"), 1 + 2 + 4);
    // A lift is its function and itself, and the binding is four.
    assert_eq!(
        added("(def y (lift (fn [a] (add (one) (add (one) a))) 1))"),
        2 + 1 + 1 + 4
    );
}

#[test]
fn each_refusal_of_a_defn_touches_nothing() {
    let mut repl = Repl::new();
    for line in [
        "(input s Int)",
        "(def x (hold s 1))",
        WORD,
        "(defgraph same [a] a)",
        "(def y (lift (fn [x] (word x 3 \"Fizz\")) x))",
        "(watch y)",
    ] {
        repl.run(line);
    }
    let before = listing(&mut repl);
    let nodes = repl.live_nodes();
    transcript(
        &mut repl,
        &[
            // Each parameter is a name, and a type if it needs one.
            (
                "(defn f [a] a)",
                &[
                    "error: nothing in the body decides the type of a: write it as (a Int), (a Bool) or (a Str)",
                ],
            ),
            (
                "(defn f [(a Float)] a)",
                &["error: Float is not a type: a parameter is an Int, a Bool or a Str"],
            ),
            (
                "(defn f [(a Int Int)] a)",
                &[
                    "error: (a Int Int) is not a parameter: it's a name, or a name and a type, as (x Int)",
                ],
            ),
            (
                "(defn f [3] 3)",
                &["error: 3 is not a parameter: it's a name, or a name and a type, as (x Int)"],
            ),
            (
                "(defn f [(a Int) (a Str)] a)",
                &["error: [a a] names a twice"],
            ),
            (
                "(defn f (a Int) a)",
                &["error: (a Int) is not a vector of parameters"],
            ),
            // The body is a value expression over the parameters alone.
            ("(defn f [] q)", &["error: f has no parameter named q"]),
            (
                "(defn f [] x)",
                &[
                    "error: x is a cell, and a defn sees only its parameters: give f a parameter for its value",
                ],
            ),
            (
                "(defn f [] s)",
                &["error: s is a stream, and a defn sees only its parameters"],
            ),
            (
                "(defn f [(a Int)] (same a))",
                &[
                    "error: same is a defgraph, which builds nodes, and a function's body only computes a value",
                ],
            ),
            (
                "(defn f [(a Int)] (map (fn [e] e) a))",
                &[
                    "error: map is a graph form, which builds nodes, and a function's body only computes a value",
                ],
            ),
            (
                "(defn f [(a Int)] (not a))",
                &["error: not takes Bool as argument 1, and a is Int"],
            ),
            // It can't call itself, or anything not defined.
            (
                "(defn f [(a Int)] (f a))",
                &["error: f can't call itself: f -> f"],
            ),
            // One namespace.
            ("(defn x [] 1)", &["error: x is already bound"]),
            ("(defn same [] 1)", &["error: same is a defgraph"]),
            ("(def word 1)", &["error: word is a defn"]),
            ("(defgraph word [a] a)", &["error: word is a defn"]),
            (
                "(defn add [] 1)",
                &["error: add is a function in the registry"],
            ),
            // It's a function of values, not of cells, and not one itself.
            (
                "(def z (word x 3 \"Fizz\"))",
                &["error: word is a function of values, and only a fn can call it"],
            ),
            ("(watch word)", &["error: no binding named word"]),
        ],
    );
    assert_eq!(listing(&mut repl), before);
    assert_eq!(repl.live_nodes(), nodes);
    transcript(&mut repl, &[("(send s 3)", &["y = Fizz"])]);
}

#[test]
fn a_call_is_checked_against_the_defn_s_signature() {
    let mut repl = Repl::new();
    transcript(
        &mut repl,
        &[
            ("(def x 1)", &[]),
            (WORD, &[]),
            ("(def y (lift (fn [x] (word x 3 \"Fizz\")) x))", &[]),
            (
                "(def z (lift (fn [x] (word x 3)) x))",
                &["error: word takes 3 arguments, not 2"],
            ),
            (
                "(def z (lift (fn [x] (word x \"3\" \"Fizz\")) x))",
                &["error: word takes Int as argument 2, and \"3\" is Str"],
            ),
            (
                "(def y (lift (fn [x] (eq (word x 3 \"\") \"\")) x))",
                &[
                    "error: y is Cell Str, and (lift (fn [x] (eq (word x 3 \"\") \"\")) x) is Cell Bool",
                ],
            ),
        ],
    );
}
