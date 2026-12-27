//! ADR 0003: the evidence for an explicit graph language, in three parts.
//!
//! - [`node_cost`]: what a node costs, against what it runs. It argues for
//!   a value language whose expressions run inside one node.
//! - [`rebuild`]: whether rebuilding a binding with `sample` is the same as
//!   a switch per slot. It argues for a switch per binding and none per
//!   slot.
//! - [`loops`]: whether a `hold` can read itself, through a `snapshot`. It
//!   argues for leaving out `accumulate`, and what else loops can build.
//!
//! With no argument it runs all three. `node-cost`, `rebuild` or `loops`
//! runs one.

mod loops;
mod node_cost;
mod rebuild;

fn main() {
    let part = std::env::args().nth(1);
    match part.as_deref() {
        Some("node-cost") => node_cost::main(),
        Some("rebuild") => rebuild::main(),
        Some("loops") => loops::main(),
        None => {
            node_cost::main();
            println!();
            rebuild::main();
            println!();
            loops::main();
        }
        Some(other) => eprintln!("no part named {other}: node-cost, rebuild or loops"),
    }
}
