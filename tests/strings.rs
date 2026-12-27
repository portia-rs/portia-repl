//! Step 5: the third type. String literals, `Str` inputs, the `Int -> Str`
//! conversion, and `if`'s second signature.

mod common;

use common::{listing, transcript};
use portia_repl::Repl;

#[test]
fn a_str_is_sent_held_and_watched_like_any_other() {
    let mut repl = Repl::new();
    transcript(
        &mut repl,
        &[
            ("(input s-in Str)", &[]),
            ("(def s (hold s-in \"hi\"))", &[]),
            ("(watch s)", &["s = hi"]),
            ("(send s-in \"yo\")", &["s = yo"]),
            (
                "(send s-in 3)",
                &["error: s-in is Stream Str, and 3 is Int"],
            ),
            ("(send s-in \"\")", &["s = "]),
            ("(def k \"lit\")", &[]),
            ("(watch k)", &["k = lit"]),
        ],
    );
    assert_eq!(
        listing(&mut repl),
        [
            "s-in : Stream Str = (input Str)",
            "s : Cell Str = (hold s-in \"hi\")",
            "k : Cell Str = \"lit\""
        ]
    );
}

#[test]
fn if_takes_the_signature_its_arguments_name() {
    let mut repl = Repl::new();
    transcript(
        &mut repl,
        &[
            ("(input p-in Bool)", &[]),
            ("(def p (hold p-in true))", &[]),
            ("(input a-in Int)", &[]),
            ("(def a (hold a-in 5))", &[]),
            ("(def i (lift (fn [p a] (if p a 0)) p a))", &[]),
            ("(def s (lift (fn [p] (if p \"yes\" \"no\")) p))", &[]),
            ("(watch i)", &["i = 5"]),
            ("(watch s)", &["s = yes"]),
            ("(send p-in false)", &["i = 0", "s = no"]),
            (
                "(def x (lift (fn [p a] (if p a \"no\")) p a))",
                &["error: if takes (Bool, Int, Int) or (Bool, Str, Str), \
                     and p a \"no\" is (Bool, Int, Str)"],
            ),
            (
                "(def x (lift (fn [p a] (if p a)) p a))",
                &["error: if takes 3 arguments, not 2"],
            ),
            (
                "(def x (lift (fn [p] (str p)) p))",
                &["error: str takes Int as argument 1, and p is Bool"],
            ),
            (
                "(def x (lift (fn [a] (add \"a\" a)) a))",
                &["error: add takes Int as argument 1, and \"a\" is Str"],
            ),
        ],
    );
}

#[test]
fn a_str_binding_is_rebound_like_any_other() {
    let mut repl = Repl::new();
    transcript(
        &mut repl,
        &[
            ("(input a-in Int)", &[]),
            ("(def a (hold a-in 5))", &[]),
            ("(input p-in Bool)", &[]),
            ("(def p (hold p-in true))", &[]),
            ("(def s (lift (fn [p] (if p \"yes\" \"no\")) p))", &[]),
            ("(watch s)", &["s = yes"]),
            ("(def s (lift (fn [a] (str a)) a))", &["s = 5"]),
            ("(send a-in 6)", &["s = 6"]),
            ("(def s a)", &["error: s is Cell Str, and a is Cell Int"]),
            ("(def t (lift (fn [p s] (if p s s)) p s))", &[]),
            (
                "(def s (lift (fn [p t] (if p t \"no\")) p t))",
                &[
                    "error: (def s (lift (fn [p t] (if p t \"no\")) p t)) would make a cycle: s -> t -> s",
                ],
            ),
        ],
    );
}
