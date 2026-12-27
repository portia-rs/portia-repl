//! Streams: an input that carries events, a watch that prints only when it
//! fires, and the line between a stream and a cell, which nothing crosses
//! without saying so.

mod common;

use common::{listing, transcript};
use portia_repl::Repl;

#[test]
fn a_watch_on_a_stream_prints_each_event_and_nothing_before_one() {
    let mut repl = Repl::new();
    transcript(
        &mut repl,
        &[
            ("(input s Int)", &[]),
            ("(send s 1)", &[]),
            // It has fired, but it has no value to print now.
            ("(watch s)", &[]),
            ("(send s 2)", &["s = 2"]),
            // The same value again is another event.
            ("(send s 2)", &["s = 2"]),
            ("(unwatch s)", &[]),
            ("(send s 3)", &[]),
        ],
    );
}

#[test]
fn a_stream_carries_each_type() {
    let mut repl = Repl::new();
    transcript(
        &mut repl,
        &[
            ("(input b Bool)", &[]),
            ("(input t Str)", &[]),
            ("(watch b)", &[]),
            ("(watch t)", &[]),
            ("(send b true)", &["b = true"]),
            ("(send t \"Fizz\")", &["t = Fizz"]),
        ],
    );
    assert_eq!(
        listing(&mut repl),
        [
            "b : Stream Bool = (input Bool)",
            "t : Stream Str = (input Str)",
        ]
    );
}

#[test]
fn a_stream_has_any_number_of_readers() {
    let mut repl = Repl::new();
    transcript(
        &mut repl,
        &[
            ("(input s Int)", &[]),
            ("(def t s)", &[]),
            ("(def u s)", &[]),
            ("(def v t)", &[]),
            ("(watch s)", &[]),
            ("(watch t)", &[]),
            ("(watch u)", &[]),
            ("(watch v)", &[]),
            ("(send s 1)", &["s = 1", "t = 1", "u = 1", "v = 1"]),
        ],
    );
}

#[test]
fn redefining_a_stream_moves_everything_downstream() {
    let mut repl = Repl::new();
    transcript(
        &mut repl,
        &[
            ("(input a Int)", &[]),
            ("(input b Int)", &[]),
            ("(def s a)", &[]),
            ("(def t s)", &[]),
            ("(watch t)", &[]),
            ("(send a 1)", &["t = 1"]),
            ("(send b 2)", &[]),
            // Moving to another stream isn't an event.
            ("(def s b)", &[]),
            ("(send a 3)", &[]),
            ("(send b 4)", &["t = 4"]),
        ],
    );
}

#[test]
fn a_defgraph_takes_a_stream_and_returns_one() {
    let mut repl = Repl::new();
    transcript(
        &mut repl,
        &[
            ("(input s Int)", &[]),
            ("(defgraph same [a] a)", &[]),
            ("(def t (same s))", &[]),
            ("(watch t)", &[]),
            ("(send s 1)", &["t = 1"]),
        ],
    );
}

#[test]
fn a_stream_binding_is_five_nodes_and_a_redefinition_adds_none() {
    let mut repl = Repl::new();
    let mut last = repl.live_nodes();
    let mut added = |repl: &mut Repl, line: &str| {
        assert!(repl.run(line).is_empty(), "{line} was refused");
        let now = repl.live_nodes();
        let added = now - last;
        last = now;
        added
    };
    // The select of its sends, and the shared stream.
    assert_eq!(added(&mut repl, "(input a Int)"), 2);
    assert_eq!(added(&mut repl, "(input b Int)"), 2);
    // Select, construct, hold, switch, and the switch shared.
    assert_eq!(added(&mut repl, "(def s a)"), 5);
    assert_eq!(added(&mut repl, "(def s b)"), 0);
}

#[test]
fn each_refusal_to_cross_between_cells_and_streams_touches_nothing() {
    let mut repl = Repl::new();
    for line in [
        "(input s Int)",
        "(input x 0)",
        "(tick c 1000)",
        "(def t s)",
        "(def y (lift (fn [a] (add a 1)) x))",
        "(defgraph up [a] (lift (fn [a] (add a 1)) a))",
        "(watch t)",
        "(watch y)",
    ] {
        repl.run(line);
    }
    let before = listing(&mut repl);
    let nodes = repl.live_nodes();
    transcript(
        &mut repl,
        &[
            // `send` is for streams, and `set` for cells.
            (
                "(send x 1)",
                &["error: x is a cell, and send is for streams: use (set x 1)"],
            ),
            (
                "(set s 1)",
                &["error: s is a stream, and set is for cells: use (send s 1)"],
            ),
            ("(send t 1)", &["error: t is not an input"]),
            ("(send c 1)", &["error: c is a tick, which its timer sets"]),
            ("(send q 1)", &["error: no binding named q"]),
            (
                "(send s true)",
                &["error: s is Stream Int, and true is Bool"],
            ),
            ("(send s x)", &["error: x is not a literal"]),
            // A binding stays what it is.
            ("(def y s)", &["error: y is Int, and s is Stream Int"]),
            ("(def t x)", &["error: t is Stream Int, and x is Int"]),
            ("(def t 1)", &["error: t is Stream Int, and 1 is Int"]),
            // A lift reads its cells' values, and a stream has none.
            (
                "(def z (lift (fn [a] (add a 1)) s))",
                &["error: s is a stream, and a lift takes only cells"],
            ),
            (
                "(def z (lift (fn [a b] (add a b)) x t))",
                &["error: t is a stream, and a lift takes only cells"],
            ),
            (
                "(def z (up s))",
                &["error: in (up s): a is a stream, and a lift takes only cells"],
            ),
            (
                "(def z (lift (fn [a] (add a s)) x))",
                &["error: s is a stream, and a fn sees only its parameters"],
            ),
            (
                "(input z Float)",
                &["error: Float is not a type or a literal"],
            ),
            ("(input s Int)", &["error: s is already bound"]),
        ],
    );
    assert_eq!(listing(&mut repl), before);
    assert_eq!(repl.live_nodes(), nodes);
    transcript(
        &mut repl,
        &[("(send s 5)", &["t = 5"]), ("(set x 5)", &["y = 6"])],
    );
}
