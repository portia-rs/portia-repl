//! What the engine does with a redefinition the REPL's checks would have
//! refused: the graph API driven directly, past the checks. Both are panics
//! in graph code, so both poison the runtime, which is why checks 3 and 4
//! run on the REPL's side before anything touches the graph.

mod common;

use std::panic::{AssertUnwindSafe, catch_unwind};

use common::{apply, define, int_input, redefine};
use portia::PumpError;
use portia_repl::graph::{Def, Graph};
use portia_repl::ty::Literal;

fn panic_message(f: impl FnOnce()) -> String {
    let payload = catch_unwind(AssertUnwindSafe(f)).expect_err("a panic");
    match payload.downcast::<String>() {
        Ok(message) => *message,
        Err(payload) => payload.downcast::<&str>().unwrap().to_string(),
    }
}

#[test]
fn a_cycle_through_two_switches_panics_at_the_move_and_poisons_the_runtime() {
    let mut graph = Graph::new();
    let a = int_input(&mut graph, "a", 1);
    let one = || Def::Literal(Literal::Int(1));
    let (x, x_key) = define(&mut graph, "x", apply("add", vec![Def::Binding(a), one()]));
    let (y, _) = define(&mut graph, "y", apply("add", vec![Def::Binding(x), one()]));
    let message = panic_message(|| {
        redefine(
            &mut graph,
            "x",
            x_key,
            apply("add", vec![Def::Binding(y), one()]),
        );
    });
    assert!(message.contains("cycle"), "{message}");
    assert_eq!(graph.runtime().try_pump(), Err(PumpError::Poisoned));
}

#[test]
fn a_definition_of_another_type_panics_in_the_construct_and_poisons_the_runtime() {
    let mut graph = Graph::new();
    let a = int_input(&mut graph, "a", 1);
    let (_, b_key) = define(
        &mut graph,
        "b",
        apply("add", vec![Def::Binding(a), Def::Literal(Literal::Int(1))]),
    );
    let message = panic_message(|| {
        redefine(&mut graph, "b", b_key, Def::Literal(Literal::Bool(true)));
    });
    assert!(
        message.contains("the checks passed a BoolCell"),
        "{message}"
    );
    assert_eq!(graph.runtime().try_pump(), Err(PumpError::Poisoned));
}
