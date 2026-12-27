//! `map` and `snapshot`: functions of a stream's events. A snapshot also
//! reads cells, as they were before the instant, and only its stream fires
//! it. A map is a snapshot with no cells.

mod common;

use common::{listing, transcript};
use portia_repl::Repl;

#[test]
fn a_map_fires_with_its_stream() {
    let mut repl = Repl::new();
    transcript(
        &mut repl,
        &[
            ("(input s Int)", &[]),
            ("(def t (map (fn [e] (mul e 2)) s))", &[]),
            ("(watch t)", &[]),
            ("(send s 1)", &["t = 2"]),
            ("(send s 1)", &["t = 2"]),
            // Its function decides what it carries.
            ("(def big (map (fn [e] (gt e 5)) t))", &[]),
            ("(watch big)", &[]),
            ("(send s 3)", &["t = 6", "big = true"]),
        ],
    );
    assert_eq!(
        listing(&mut repl)[1..],
        [
            "t : Stream Int = (map (fn [e] (mul e 2)) s)",
            "big : Stream Bool = (map (fn [e] (gt e 5)) t)",
        ]
    );
}

#[test]
fn a_snapshot_fires_with_its_stream_and_never_with_its_cells() {
    let mut repl = Repl::new();
    transcript(
        &mut repl,
        &[
            ("(input s Int)", &[]),
            ("(input x-in Int)", &[]),
            ("(def x (hold x-in 10))", &[]),
            ("(def t (snapshot (fn [e a] (add e a)) s x))", &[]),
            ("(watch t)", &[]),
            ("(send s 1)", &["t = 11"]),
            ("(send x-in 20)", &[]),
            ("(send s 1)", &["t = 21"]),
        ],
    );
}

#[test]
fn a_snapshot_reads_a_cell_as_it_was_before_the_instant() {
    // The event that steps `c` is the one that reads it.
    for seed in 0..16 {
        let mut repl = Repl::new();
        repl.set_shuffle_seed(Some(seed));
        transcript(
            &mut repl,
            &[
                ("(input s Int)", &[]),
                ("(def c (hold s 0))", &[]),
                ("(def change (snapshot (fn [e c] (sub e c)) s c))", &[]),
                ("(watch change)", &[]),
                ("(send s 5)", &["change = 5"]),
                ("(send s 7)", &["change = 2"]),
                ("(send s 4)", &["change = -3"]),
            ],
        );
    }
}

#[test]
fn a_snapshot_reads_up_to_five_cells_in_order() {
    let mut repl = Repl::new();
    repl.run("(input s Str)");
    for name in ["a", "b", "c", "d", "e"] {
        repl.run(&format!("(def {name} \"{name}\")"));
    }
    for (cells, joined) in [
        ("a", "sa"),
        ("a b", "sab"),
        ("a b c", "sabc"),
        ("a b c d", "sabcd"),
        ("a b c d e", "sabcde"),
    ] {
        let body = cells
            .split(' ')
            .fold("s".to_string(), |body, cell| format!("(cat {body} {cell})"));
        let name = format!("t-{}", joined.len());
        repl.run(&format!(
            "(def {name} (snapshot (fn [s {cells}] {body}) s {cells}))"
        ));
        repl.run(&format!("(watch {name})"));
        let printed = repl.run("(send s \"s\")");
        assert!(
            printed.contains(&format!("{name} = {joined}")),
            "{printed:?}"
        );
    }
}

#[test]
fn they_nest_and_a_hold_takes_one_whole() {
    let mut repl = Repl::new();
    transcript(
        &mut repl,
        &[
            ("(input s Int)", &[]),
            ("(def x 3)", &[]),
            // A map of a snapshot, whose cells are a lift and a literal.
            (
                "(def t (map (fn [e] (neg e)) (snapshot (fn [e a n] (add (mul e a) n)) s (lift (fn [x] (add x 1)) x) 100)))",
                &[],
            ),
            ("(watch t)", &[]),
            ("(send s 2)", &["t = -108"]),
            ("(def c (hold (map (fn [e] (str e)) s) \"none\"))", &[]),
            ("(watch c)", &["c = none"]),
            ("(send s 7)", &["t = -128", "c = 7"]),
        ],
    );
}

#[test]
fn a_defgraph_builds_them_over_its_parameters() {
    let mut repl = Repl::new();
    transcript(
        &mut repl,
        &[
            ("(input s Int)", &[]),
            (
                "(defgraph scaled [s by] (snapshot (fn [e by] (mul e by)) s by))",
                &[],
            ),
            ("(def t (scaled s 10))", &[]),
            ("(watch t)", &[]),
            ("(send s 4)", &["t = 40"]),
            (
                "(def u (scaled 4 s))",
                &["error: in (scaled 4 s): s is a cell, and a snapshot takes a stream"],
            ),
        ],
    );
}

#[test]
fn a_redefinition_moves_everything_downstream() {
    let mut repl = Repl::new();
    transcript(
        &mut repl,
        &[
            ("(input s Int)", &[]),
            ("(def t (map (fn [e] (add e 1)) s))", &[]),
            ("(def c (hold t 0))", &[]),
            ("(watch c)", &["c = 0"]),
            ("(send s 1)", &["c = 2"]),
            // `c` isn't redefined, so it keeps its value.
            ("(def t (snapshot (fn [e a] (mul e a)) s 10))", &[]),
            ("(send s 2)", &["c = 20"]),
        ],
    );
}

#[test]
fn each_is_its_function_and_one_node_besides_the_binding() {
    let mut repl = Repl::new();
    repl.run("(input s Int)");
    repl.run("(def x 1)");
    let start = repl.live_nodes();
    // Five for a stream's binding.
    repl.run("(def t (map (fn [e] (add e 1)) s))");
    assert_eq!(repl.live_nodes(), start + 2 + 5);
    // However many cells it reads.
    let start = repl.live_nodes();
    repl.run("(def u (snapshot (fn [e a b c] (add e a)) s x x x))");
    assert_eq!(repl.live_nodes(), start + 2 + 5);
    // A definition left behind is collected.
    let start = repl.live_nodes();
    repl.run("(def u (map (fn [e] e) s))");
    assert_eq!(repl.live_nodes(), start);
}

#[test]
fn each_refusal_of_a_map_or_a_snapshot_touches_nothing() {
    let mut repl = Repl::new();
    for line in [
        "(input s Int)",
        "(def x 1)",
        "(def t (map (fn [e] (add e 1)) s))",
        "(watch t)",
    ] {
        repl.run(line);
    }
    let before = listing(&mut repl);
    let nodes = repl.live_nodes();
    transcript(
        &mut repl,
        &[
            // A stream first, then cells.
            (
                "(def u (map (fn [e] e) x))",
                &["error: x is a cell, and a map takes a stream"],
            ),
            (
                "(def u (snapshot (fn [e a] e) x s))",
                &["error: x is a cell, and a snapshot takes a stream"],
            ),
            (
                "(def u (snapshot (fn [e a] e) s t))",
                &["error: t is a stream, and a snapshot takes only cells after its stream"],
            ),
            // The right number of each.
            ("(def u (map))", &["error: map takes a fn and a stream"]),
            (
                "(def u (map (fn [e] e)))",
                &["error: map takes a fn and a stream"],
            ),
            (
                "(def u (map (fn [e a] e) s x))",
                &["error: map takes a fn and a stream"],
            ),
            (
                "(def u (snapshot (fn [e] e) s))",
                &["error: snapshot takes a fn, a stream and at least one cell"],
            ),
            (
                "(def u (snapshot (fn [e a b c d f g] e) s x x x x x x))",
                &["error: snapshot takes at most 5 cells, not 6"],
            ),
            // A parameter for each.
            (
                "(def u (map (fn [] 1) s))",
                &["error: the fn takes 0 parameters, and the map passes it 1 event"],
            ),
            (
                "(def u (snapshot (fn [e] e) s x))",
                &["error: the fn takes 1 parameter, and the snapshot passes it 1 event and 1 cell"],
            ),
            // A cell its body wants is an argument, which a map can't take.
            (
                "(def u (map (fn [e] (add e x)) s))",
                &["error: x is a cell, and a fn sees only its parameters: pass x to a snapshot"],
            ),
            (
                "(def u (snapshot (fn [e a] (add e x)) s 1))",
                &["error: x is a cell, and a fn sees only its parameters: pass x to the snapshot"],
            ),
            (
                "(defgraph up [s] (map (fn [e] (add e x)) s))",
                &[
                    "error: x is a cell, and a fn sees only its parameters: give up a parameter for it, and pass that to a snapshot",
                ],
            ),
            (
                "(def u (map s (fn [e] e)))",
                &[
                    "error: s is a stream: a map takes (fn [param ...] expr), or the name of a function",
                ],
            ),
            (
                "(def u (map (fn [e] (map (fn [f] f) e)) s))",
                &[
                    "error: map is a graph form, which builds nodes, and a function's body only computes a value",
                ],
            ),
            // The fn is typed from what it's applied to.
            (
                "(def u (map (fn [e] (not e)) s))",
                &["error: not takes Bool as argument 1, and e is Int"],
            ),
            (
                "(def t (map (fn [e] (str e)) s))",
                &["error: t is Stream Int, and (map (fn [e] (str e)) s) is Stream Str"],
            ),
            (
                "(def t (map (fn [t] t) t))",
                &["error: (def t (map (fn [t] t) t)) would make a cycle: t -> t"],
            ),
            // Only a hold can be state, here too.
            (
                "(def u (snapshot (fn [e a] e) s (hold s 0)))",
                &[
                    "error: a hold keeps state, so it has to be a binding of its own: def it, and use its name here",
                ],
            ),
        ],
    );
    assert_eq!(listing(&mut repl), before);
    assert_eq!(repl.live_nodes(), nodes);
    transcript(&mut repl, &[("(send s 5)", &["t = 6"])]);
}
