//! `lift`: a fn of values over one to five cells, which is the only way a
//! registry function reaches the graph. Its cells are graph expressions; its
//! fn's body is a value expression, which sees only the fn's parameters.

mod common;

use common::{listing, transcript};
use portia_repl::Repl;

#[test]
fn every_graph_expression_can_be_a_cell() {
    let mut repl = Repl::new();
    transcript(
        &mut repl,
        &[
            ("(input x-in Int)", &[]),
            ("(def x (hold x-in 2))", &[]),
            ("(defgraph twice [a] (lift (fn [a] (add a a)) a))", &[]),
            // A binding, a literal, a lift and a defgraph's call.
            (
                "(def y (lift (fn [a n m t] (add (add (mul a n) m) t)) x 10 (lift (fn [a] (neg a)) x) (twice x)))",
                &[],
            ),
            ("(watch y)", &["y = 22"]),
            ("(send x-in 3)", &["y = 33"]),
        ],
    );
}

#[test]
fn a_lift_takes_up_to_five_cells() {
    let mut repl = Repl::new();
    transcript(
        &mut repl,
        &[
            ("(input x-in Int)", &[]),
            ("(def x (hold x-in 1))", &[]),
            (
                "(def five (lift (fn [a b c d e] (add a (add b (add c (add d e))))) x x x x x))",
                &[],
            ),
            ("(watch five)", &["five = 5"]),
            ("(send x-in 2)", &["five = 10"]),
        ],
    );
}

#[test]
fn a_parameter_may_share_a_binding_s_name_and_means_its_cell() {
    let mut repl = Repl::new();
    transcript(
        &mut repl,
        &[
            ("(input x-in Int)", &[]),
            ("(def x (hold x-in 1))", &[]),
            ("(input y-in Int)", &[]),
            ("(def y (hold y-in 100))", &[]),
            ("(def z (lift (fn [x] (add x 1)) y))", &[]),
            ("(def same (lift (fn [x] x) x))", &[]),
            ("(watch z)", &["z = 101"]),
            ("(watch same)", &["same = 1"]),
            ("(send x-in 2)", &["same = 2"]),
        ],
    );
}

#[test]
fn a_body_s_overloads_resolve_from_its_cells_types() {
    let mut repl = Repl::new();
    transcript(
        &mut repl,
        &[
            ("(input n-in Int)", &[]),
            ("(def n (hold n-in 3))", &[]),
            ("(input s-in Str)", &[]),
            ("(def s (hold s-in \"a\"))", &[]),
            (
                "(def both (lift (fn [n s] (and (eq n 3) (eq s \"a\"))) n s))",
                &[],
            ),
            ("(watch both)", &["both = true"]),
            ("(send s-in \"b\")", &["both = false"]),
        ],
    );
}

#[test]
fn each_refusal_of_a_lift_touches_nothing() {
    let mut repl = Repl::new();
    for line in [
        "(input x-in Int)",
        "(def x (hold x-in 1))",
        "(input z-in Int)",
        "(def z (hold z-in 2))",
        "(defgraph twice [a] (lift (fn [a] (add a a)) a))",
        "(def y (lift (fn [a] (add a 1)) x))",
        "(watch y)",
    ] {
        repl.run(line);
    }
    let before = listing(&mut repl);
    let nodes = repl.live_nodes();
    transcript(
        &mut repl,
        &[
            // A registry function runs inside a lift, never over cells.
            (
                "(def w (add x 1))",
                &["error: add is a function of values, and only a fn can call it"],
            ),
            (
                "(def w (lift (fn [a] (add a z)) x))",
                &["error: z is a cell, and a fn sees only its parameters: pass z to the lift"],
            ),
            (
                "(def w (lift (fn [a] (add a q)) x))",
                &["error: the fn has no parameter named q"],
            ),
            // A fn's body computes a value, and builds nothing.
            (
                "(def w (lift (fn [a] (lift (fn [b] b) a)) x))",
                &[
                    "error: lift is a graph form, which builds nodes, and a function's body only computes a value",
                ],
            ),
            (
                "(def w (lift (fn [a] (twice a)) x))",
                &[
                    "error: twice is a defgraph, which builds nodes, and a function's body only computes a value",
                ],
            ),
            // A fn lives only in a combinator's function slot.
            (
                "(def w (fn [a] a))",
                &["error: a fn can only be the function of a lift, map, snapshot, filter or merge"],
            ),
            (
                "(def w (lift (fn [a] (fn [b] b)) x))",
                &["error: a fn can only be the function of a lift, map, snapshot, filter or merge"],
            ),
            (
                "(def w (lift add x))",
                &["error: add takes 2 parameters, and the lift passes it 1 cell"],
            ),
            (
                "(def w (lift (fn [a]) x))",
                &[
                    "error: (fn [a]) is not a function: a lift takes (fn [param ...] expr), or the name of a function",
                ],
            ),
            (
                "(def w (lift (fn a a) x))",
                &["error: a is not a vector of parameters"],
            ),
            (
                "(def w (lift (fn [a a] a) x x))",
                &["error: [a a] names a twice"],
            ),
            // One to five cells, and a parameter for each.
            (
                "(def w (lift (fn [] 5)))",
                &["error: lift takes a fn and at least one cell"],
            ),
            (
                "(def w (lift))",
                &["error: lift takes a fn and at least one cell"],
            ),
            (
                "(def w (lift (fn [a b c d e f] a) x x x x x x))",
                &["error: lift takes at most 5 cells, not 6"],
            ),
            (
                "(def w (lift (fn [a b] a) x))",
                &["error: the fn takes 2 parameters, and the lift passes it 1 cell"],
            ),
            // The cells are checked as any graph expression is.
            (
                "(def w (lift (fn [a] a) q))",
                &["error: no binding named q"],
            ),
            // A redefinition is refused the same way, and keeps its type.
            (
                "(def y (lift (fn [a] (eq a 1)) x))",
                &["error: y is Cell Int, and (lift (fn [a] (eq a 1)) x) is Cell Bool"],
            ),
            (
                "(def lift 1)",
                &["error: lift is a form, and cannot be a name"],
            ),
        ],
    );
    assert_eq!(listing(&mut repl), before);
    assert_eq!(repl.live_nodes(), nodes);
    transcript(&mut repl, &[("(send x-in 2)", &["y = 3"])]);
}
