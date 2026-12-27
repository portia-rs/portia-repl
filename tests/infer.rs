//! A `defn`'s parameters' types, from its body: each call narrows what its
//! arguments can be, and they narrow which of an overload's signatures it
//! is. What the body leaves open is an error, and never a generic type.

mod common;

use common::transcript;
use portia_repl::Repl;

/// The type `(graph)` shows for `defn`, or the error.
fn inferred(setup: &[&str], params_and_body: &str) -> String {
    let mut repl = Repl::new();
    for line in setup {
        assert_eq!(repl.run(line), Vec::<String>::new(), "`{line}` printed");
    }
    let printed = repl.run(&format!("(defn f {params_and_body})"));
    if let [error] = printed.as_slice() {
        return error.clone();
    }
    let graph = repl.run("(graph)");
    let line = graph.iter().find(|line| line.starts_with("f : ")).unwrap();
    line["f : ".len()..line.find(" = ").unwrap()].to_string()
}

#[test]
fn a_body_decides_its_parameters_types() {
    for (defn, ty) in [
        // From the one signature of what each is passed to.
        ("[a b] (add a b)", "(Int, Int) -> Int"),
        ("[p] (not p)", "(Bool) -> Bool"),
        ("[s] (cat s s)", "(Str) -> Str"),
        ("[] 1", "() -> Int"),
        // From an overload that another argument settles.
        ("[a] (eq a 3)", "(Int) -> Bool"),
        ("[a] (eq \"x\" a)", "(Str) -> Bool"),
        ("[c a] (if c a \"\")", "(Bool, Str) -> Str"),
        (
            "[x n w] (if (eq (mod x n) 0) w \"\")",
            "(Int, Int, Str) -> Str",
        ),
        // From where the overload's result goes, a level or two out.
        ("[c a b] (add (if c a b) 1)", "(Bool, Int, Int) -> Int"),
        (
            "[c a b] (cat (if c (if c a b) b) \"\")",
            "(Bool, Str, Str) -> Str",
        ),
        // From another call, whichever comes first.
        ("[a b] (and (eq a b) (gt b 0))", "(Int, Int) -> Bool"),
        ("[a b] (and (gt b 0) (eq a b))", "(Int, Int) -> Bool"),
        // Along a chain of them.
        (
            "[a b c d] (and (eq a b) (and (eq b c) (and (eq c d) (eq d \"\"))))",
            "(Str, Str, Str, Str) -> Bool",
        ),
    ] {
        assert_eq!(inferred(&[], defn), ty, "{defn}");
    }
}

#[test]
fn a_type_can_be_written_and_the_rest_follow() {
    for (defn, ty) in [
        ("[(a Int) b] (eq a b)", "(Int, Int) -> Bool"),
        ("[a (b Str)] (eq a b)", "(Str, Str) -> Bool"),
        ("[(a Int)] (add a 1)", "(Int) -> Int"),
        ("[(a Bool) b] (add b 1)", "(Bool, Int) -> Int"),
    ] {
        assert_eq!(inferred(&[], defn), ty, "{defn}");
    }
}

#[test]
fn a_defn_it_calls_decides_them_too() {
    let same = ["(defn same [(a Str) b] (eq a b))"];
    assert_eq!(inferred(&same, "[a b] (same a b)"), "(Str, Str) -> Bool");
    assert_eq!(
        inferred(&same, "[c a b] (same (if c a b) \"\")"),
        "(Bool, Str, Str) -> Bool"
    );
}

#[test]
fn what_the_body_leaves_open_has_to_be_written() {
    for (defn, error) in [
        // Only the types it could be.
        (
            "[a b] (eq a b)",
            "error: nothing in the body decides the type of a: write it as (a Int) or (a Str)",
        ),
        (
            "[c a b] (if c a b)",
            "error: nothing in the body decides the type of a: write it as (a Int) or (a Str)",
        ),
        // A parameter that's only returned, or not used, could be anything.
        (
            "[a] a",
            "error: nothing in the body decides the type of a: write it as (a Int), (a Bool) or (a Str)",
        ),
        (
            "[a b] (add a 1)",
            "error: nothing in the body decides the type of b: write it as (b Int), (b Bool) or (b Str)",
        ),
    ] {
        assert_eq!(inferred(&[], defn), error, "{defn}");
    }
}

#[test]
fn a_mistake_is_refused_as_it_is_with_the_types_written() {
    for (defn, error) in [
        (
            "[a] (add a (if (not a) 1 2))",
            "error: add takes Int as argument 1, and a is Bool",
        ),
        (
            "[a] (add a \"\")",
            "error: add takes Int as argument 2, and \"\" is Str",
        ),
        (
            "[(a Str)] (add a 1)",
            "error: add takes Int as argument 1, and a is Str",
        ),
        (
            "[a] (if (gt a 0) a \"\")",
            "error: if takes (Bool, Int, Int) or (Bool, Str, Str), and (gt a 0) a \"\" is (Bool, Int, Str)",
        ),
        ("[a] (frob a)", "error: no function named frob"),
    ] {
        assert_eq!(inferred(&[], defn), error, "{defn}");
    }
    // One parameter can't be two types at once.
    let g = ["(defn g [(a Int) (b Str)] a)"];
    assert_eq!(
        inferred(&g, "[a] (g a a)"),
        "error: g takes Str as argument 2, and a is Int"
    );
}

#[test]
fn a_redefinition_keeps_the_types_it_does_not_write() {
    let mut repl = Repl::new();
    transcript(
        &mut repl,
        &[
            ("(defn same [(a Int) b] (eq a b))", &[]),
            ("(def y (lift (fn [x] (same x 3)) 4))", &[]),
            ("(watch y)", &["y = false"]),
            // On its own, neither body would decide them.
            ("(defn same [a b] (eq b a))", &["y = false"]),
            ("(defn same [a b] true)", &["y = true"]),
            (
                "(defn same [(a Str) b] true)",
                &[
                    "error: same is (Int, Int) -> Bool, and y calls it, so it can't become (Str, Int) -> Bool",
                ],
            ),
            (
                "(defn same [a b] (not a))",
                &["error: not takes Bool as argument 1, and a is Int"],
            ),
            (
                "(defn same [a b c] (eq a b))",
                &[
                    "error: same takes 2 parameters, and y calls it, so a redefinition can't make that 3",
                ],
            ),
        ],
    );
}

#[test]
fn a_deep_body_takes_no_longer_than_it_should() {
    // Overloads nested in overloads, which are settled only at the bottom.
    let body = (0..200).fold("a".to_string(), |body, _| format!("(if c {body} b)"));
    let defn = format!("[c a b] (if c {body} \"\")");
    assert_eq!(inferred(&[], &defn), "(Bool, Str, Str) -> Str");
}
