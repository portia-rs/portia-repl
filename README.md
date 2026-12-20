# portia-repl

A typed binding REPL over one running [Portia](https://github.com/portia-rs/portia)
graph, and the first steps towards a live-editable programming image in the tradition
of Lisp and Smalltalk, built on FRP with Sodium's semantics as Portia implements them.

It began as a probe: can `construct`, Portia's counterpart of Sodium's `execute`, carry
live rewiring of a running, strongly typed graph, and is it ergonomic to do so? The
findings are a note in the RFD repository. The harness that produced them is tagged
[`findings-harness`](https://github.com/portia-rs/portia-repl/tree/findings-harness).
Since then the REPL's state has moved into the graph, as
[record 0002](docs/decisions/records/0002-the-repl-s-state-lives-in-the-graph.md) says,
and the project is developed on its own terms rather than as a probe.

It grew inside the Portia repository, first as `bough-repl`, and moved here with its
history after Portia 0.0.1. It now depends on the published `portia = "0.0.1"`. Commit
messages from before the move can mention work that stayed behind in
[portia-rs/portia at `v0.0.1`](https://github.com/portia-rs/portia/tree/v0.0.1).

`cargo run`, then `(help)` for the commands. `cargo run < fizzbuzz.portia` runs the
FizzBuzz demo.
