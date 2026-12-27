//! `defgraph`: a name for a body of graph building, which each call builds
//! afresh with its arguments for the parameters. The body names only its
//! parameters; its types are checked at each call.

mod common;

use common::{TICK, listing, ticking, transcript, with_manual_clock};
use portia_repl::Repl;

const WORD_FOR_MOD_N: &str = "(defgraph word-for-mod-n [x n word] (lift (fn [x n word] (if (eq (mod x n) 0) word \"\")) x n word))";

fn repl(lines: &[&str]) -> Repl {
    let mut repl = Repl::new();
    for line in lines {
        assert_eq!(repl.run(line), Vec::<String>::new(), "`{line}` printed");
    }
    repl
}

/// The demo with Fizz, Buzz and Splash as three calls of one defgraph.
#[test]
fn fizz_buzz_and_splash_are_one_defgraph_called_three_times() {
    let (mut repl, ticks) = with_manual_clock();
    ticking(
        &mut repl,
        &ticks,
        &[
            ("(input in Int)", &[]),
            ("(tick t 1000)", &[]),
            ("(def x (hold in 1))", &[]),
            (WORD_FOR_MOD_N, &[]),
            ("(def fizz (word-for-mod-n x 3 \"Fizz\"))", &[]),
            ("(def buzz (word-for-mod-n x 5 \"Buzz\"))", &[]),
            (
                "(def words (lift (fn [fizz buzz] (cat fizz buzz)) fizz buzz))",
                &[],
            ),
            (
                "(def out (lift (fn [words x] (if (eq words \"\") (str x) words)) words x))",
                &[],
            ),
            ("(watch out)", &["out = 1"]),
            ("(send in 3)", &["out = Fizz"]),
            ("(send in 10)", &["out = Buzz"]),
            // A binding built by a call follows its arguments' bindings.
            ("(def x (hold t 0))", &["out = FizzBuzz"]),
            (TICK, &["out = 1"]),
            (TICK, &["out = 2"]),
            (TICK, &["out = Fizz"]),
            (TICK, &["out = 4"]),
            (TICK, &["out = Buzz"]),
            (TICK, &["out = Fizz"]),
            (TICK, &["out = 7"]),
            ("(def splash (word-for-mod-n x 7 \"Splash\"))", &[]),
            (
                "(def words (lift (fn [fizz buzz splash] (cat (cat fizz buzz) splash)) fizz buzz splash))",
                &["out = Splash"],
            ),
            (TICK, &["out = 8"]),
            (TICK, &["out = Fizz"]),
            (TICK, &["out = Buzz"]),
            (TICK, &["out = 11"]),
            (TICK, &["out = Fizz"]),
            (TICK, &["out = 13"]),
            (TICK, &["out = Splash"]),
        ],
    );
    assert_eq!(ticks.timers(), 1, "the timer was never restarted");
}

#[test]
fn a_call_builds_what_the_body_written_out_builds() {
    let mut repl = repl(&["(input x-in Int)", "(def x (hold x-in 1))", WORD_FOR_MOD_N]);
    let start = repl.live_nodes();
    repl.run("(def fizz (word-for-mod-n x 3 \"Fizz\"))");
    let called = repl.live_nodes() - start;
    let start = repl.live_nodes();
    repl.run("(def buzz (lift (fn [x n word] (if (eq (mod x n) 0) word \"\")) x 3 \"Fizz\"))");
    assert_eq!(repl.live_nodes() - start, called);
    // A constant for each literal argument, the function and the lift, and
    // the four nodes of the binding.
    assert_eq!(called, 2 + 2 + 4);
}

#[test]
fn an_argument_named_twice_in_the_body_is_built_once() {
    let mut repl = repl(&[
        "(input x-in Int)",
        "(def x (hold x-in 1))",
        "(defgraph twice [a] (lift (fn [a] (add a a)) a))",
    ]);
    let start = repl.live_nodes();
    // A function and a lift for the argument, and the same for the body.
    repl.run("(def y (twice (lift (fn [x] (mul x 2)) x)))");
    assert_eq!(repl.live_nodes(), start + 2 + 2 + 4);
    // Written out, the argument is built twice.
    let start = repl.live_nodes();
    repl.run(
        "(def z (lift (fn [a b] (add a b)) (lift (fn [x] (mul x 2)) x) (lift (fn [x] (mul x 2)) x)))",
    );
    assert_eq!(repl.live_nodes(), start + 2 + 2 + 2 + 4);
    transcript(
        &mut repl,
        &[("(watch y)", &["y = 4"]), ("(send x-in 3)", &["y = 12"])],
    );
}

#[test]
fn a_defgraph_calls_one_defined_before_it_and_composes_in_nesting() {
    let mut repl = repl(&[
        "(input x-in Int)",
        "(def x (hold x-in 15))",
        WORD_FOR_MOD_N,
        "(defgraph fizzbuzz [x] (lift (fn [f b] (cat f b)) (word-for-mod-n x 3 \"Fizz\") (word-for-mod-n x 5 \"Buzz\")))",
        "(defgraph label [x] (lift (fn [w n] (if (eq w \"\") (str n) w)) (fizzbuzz x) x))",
        "(def out (label (lift (fn [x] (add x 0)) x)))",
    ]);
    transcript(
        &mut repl,
        &[
            ("(watch out)", &["out = FizzBuzz"]),
            ("(send x-in 7)", &["out = 7"]),
            ("(send x-in 9)", &["out = Fizz"]),
        ],
    );
}

#[test]
fn a_body_s_types_are_checked_at_each_call() {
    let mut repl = repl(&[
        "(input p-in Bool)",
        "(def p (hold p-in true))",
        "(input a-in Int)",
        "(def a (hold a-in 5))",
        "(defgraph pick [c x y] (lift (fn [c x y] (if c x y)) c x y))",
        "(def i (pick p a 0))",
        "(def s (pick p \"yes\" \"no\"))",
    ]);
    transcript(
        &mut repl,
        &[
            ("(watch i)", &["i = 5"]),
            ("(watch s)", &["s = yes"]),
            ("(send p-in false)", &["i = 0", "s = no"]),
            (
                "(def x (pick p a \"no\"))",
                &[
                    "error: in (pick p a \"no\"): if takes (Bool, Int, Int) or (Bool, Str, Str), \
                     and c x y is (Bool, Int, Str)",
                ],
            ),
        ],
    );
}

#[test]
fn a_defgraph_is_checked_for_what_it_names_and_builds_nothing() {
    let mut repl = repl(&["(input x-in Int)", "(def x (hold x-in 1))", "(def k 2)"]);
    let nodes = repl.live_nodes();
    transcript(
        &mut repl,
        &[
            (
                "(defgraph w [in n word] (lift (fn [x n word] (if (eq (mod x n) 0) word \"\")) x n word))",
                &["error: the body of w names x, which is not one of its parameters"],
            ),
            (
                "(defgraph w [a] (add a 1))",
                &["error: add is a function of values, and only a lift's fn can call it"],
            ),
            (
                "(defgraph w [a n] (lift (fn [a] (add a n)) a))",
                &["error: the fn has no parameter named n"],
            ),
            (
                "(defgraph w [a] (frob a))",
                &["error: no function named frob"],
            ),
            (
                "(defgraph w [a] (lift (fn [a] (add a)) a))",
                &["error: add takes 2 arguments, not 1"],
            ),
            ("(defgraph w [a] (w a))", &["error: no function named w"]),
            ("(defgraph w [a] [a])", &["error: [a] is not an expression"]),
            (
                "(defgraph w [a] ((add a 1)))",
                &["error: ((add a 1)) does not start with a function's name"],
            ),
            ("(defgraph w [a a] a)", &["error: [a a] names a twice"]),
            ("(defgraph w [1] 1)", &["error: 1 cannot be a name"]),
            (
                "(defgraph w (a) a)",
                &["error: (a) is not a vector of parameters"],
            ),
            (
                "(defgraph w a)",
                &["error: defgraph takes 3 arguments, not 2: (defgraph name [param ...] expr)"],
            ),
            (
                "(defgraph add [a] a)",
                &["error: add is a function in the registry"],
            ),
            ("(defgraph k [a] a)", &["error: k is already bound"]),
            ("(defgraph twice [a] (lift (fn [a] (add a a)) a))", &[]),
            (
                "(defgraph twice [a] (lift (fn [a] (mul a 2)) a))",
                &[
                    "error: twice is a defgraph, and a defgraph cannot be redefined: \
                     the bindings built from it would not follow",
                ],
            ),
            ("(def twice 1)", &["error: twice is a defgraph"]),
            ("(input twice Int)", &["error: twice is a defgraph"]),
            // A defgraph of no parameters is a constant body.
            ("(defgraph seven [] 7)", &[]),
        ],
    );
    assert_eq!(repl.live_nodes(), nodes);
    assert_eq!(
        listing(&mut repl),
        [
            "(defgraph twice [a] (lift (fn [a] (add a a)) a))",
            "(defgraph seven [] 7)",
            "x-in : Stream Int = (input Int)",
            "x : Cell Int = (hold x-in 1)",
            "k : Cell Int = 2",
        ]
    );
}

/// A defgraph's body can't name a binding, so the refusal of one in a fn
/// there says to bring it in as an argument, and doing that works.
#[test]
fn a_binding_in_a_fn_of_a_defgraph_has_to_come_in_as_an_argument() {
    let mut repl = repl(&[
        "(input x-in Int)",
        "(def x (hold x-in 1))",
        "(input z-in Int)",
        "(def z (hold z-in 2))",
    ]);
    transcript(
        &mut repl,
        &[
            (
                "(defgraph g [p] (lift (fn [a] (add a z)) p))",
                &["error: z is a cell, and a fn sees only its parameters: \
                     give g a parameter for it, and pass that to the lift"],
            ),
            // Its own parameter shares a binding's name, so only the lift
            // is missing it.
            (
                "(defgraph g [p z] (lift (fn [a] (add a z)) p))",
                &["error: z is a cell, and a fn sees only its parameters: pass z to the lift"],
            ),
            ("(defgraph g [p q] (lift (fn [a b] (add a b)) p q))", &[]),
            ("(def y (g x z))", &[]),
            ("(watch y)", &["y = 3"]),
        ],
    );
}

#[test]
fn a_rejected_call_names_the_call_and_touches_nothing() {
    let mut repl = repl(&[
        "(input x-in Int)",
        "(def x (hold x-in 1))",
        "(defgraph twice [a] (lift (fn [a] (add a a)) a))",
        "(defgraph quad [b] (twice (twice b)))",
        "(def y (quad x))",
    ]);
    repl.run("(watch y)");
    let before = listing(&mut repl);
    let nodes = repl.live_nodes();
    transcript(
        &mut repl,
        &[
            (
                "(def z (twice))",
                &["error: twice takes 1 arguments, not 0"],
            ),
            ("(def z (twice q))", &["error: no binding named q"]),
            (
                "(def z (twice true))",
                &["error: in (twice true): add takes Int as argument 1, and a is Bool"],
            ),
            (
                "(def z (quad \"s\"))",
                &[
                    "error: in (quad \"s\"): in (twice b): add takes Int as argument 1, and a is Str",
                ],
            ),
            (
                "(def y (lift (fn [n] (str n)) (quad x)))",
                &["error: y is Cell Int, and (lift (fn [n] (str n)) (quad x)) is Cell Str"],
            ),
        ],
    );
    assert_eq!(listing(&mut repl), before);
    assert_eq!(repl.live_nodes(), nodes);
    transcript(&mut repl, &[("(send x-in 2)", &["y = 8"])]);
}

#[test]
fn the_cycle_check_sees_a_binding_passed_to_a_call() {
    let mut repl = repl(&[
        "(input a-in Int)",
        "(def a (hold a-in 1))",
        "(defgraph twice [a] (lift (fn [a] (add a a)) a))",
        "(def x (lift (fn [a] (add a 1)) a))",
        "(def y (twice x))",
    ]);
    transcript(
        &mut repl,
        &[(
            "(def x (twice y))",
            &["error: (def x (twice y)) would make a cycle: x -> y -> x"],
        )],
    );
}
