//! ADR 0003: the evidence for an explicit graph language, in two parts.
//!
//! - [`node_cost`]: what a node costs, against what it runs. It argues for
//!   a value language whose expressions run inside one node.
//! - [`rebuild`]: whether rebuilding a binding with `sample` is the same as
//!   a switch per slot. It argues for a switch per binding and none per
//!   slot.
//!
//! With no argument it runs both. `node-cost` or `rebuild` runs one.

mod node_cost;
mod rebuild;

fn main() {
    let part = std::env::args().nth(1);
    match part.as_deref() {
        Some("node-cost") => node_cost::main(),
        Some("rebuild") => rebuild::main(),
        None => {
            node_cost::main();
            println!();
            rebuild::main();
        }
        Some(other) => eprintln!("no part named {other}: node-cost or rebuild"),
    }
}
