# 0002 -- The REPL's state lives in the graph

<details>
<summary><strong>Status:</strong> Implemented 2026-12-10</summary>

| Date | Transition |
| --- | --- |
| 2026-12-01 | Drafted |
| 2026-12-10 | Accepted |
| 2026-12-10 | Implemented |

</details>

## Context

The REPL started as a probe: can `construct` carry live rewiring of a running,
strongly typed graph, and is it ergonomic to do so? It answered that with the
graph as a build server. One `Input<Command>` and a root `construct` build what
a command says, and everything that decides what to build lives in Rust structs
outside the graph:

- the namespace: each binding's name, type, node, definition as typed, the
  bindings it names, and whether a timer drives it
- the defgraphs
- the checker, the cycle check, `help` and `graph`
- the watches, as listeners, and the buffer of printed lines
- the clock
- `Made`, a slot a listener fills so `Repl` can pick up what the construct
  built, and the `Anchored` that keeps it alive meanwhile

The harness as it stood is tagged
[`findings-harness`](https://github.com/portia-rs/portia-repl/tree/findings-harness).

The goal now is for the REPL to be mostly a Portia program: lines in, effects
out, with the driver keeping only what has to be I/O. That tests Portia much
harder than a build server does, and it's the shape we expect real programs on
Portia to want.

Four things had to be true for this to work, and each was checked against
`portia 0.0.1` between 2026-11-29 and 2026-12-08.

**A namespace can be a cell, with nothing anchored.** A `cell_loop` of an `Env`
holding cells, snapshotted by a checker, built from by a construct, and folded
back by an `accumulate`, keeps its bindings alive through collection because
`Env` is traced. Dropping a binding from `Env` frees its node. Errors come out
as a stream. Nothing depends on the order nodes evaluate in. And it all holds
the same with `accumulate_mut` closed into a `state_loop`, which changes `Env`
in place instead of cloning it on every change: the run asserts that both
print the same lines, live counts included, under every order.
`0002-the-repl-s-state-lives-in-the-graph`, an experiment retired when this
record was implemented, prints the following. The tag
[`adr-0002-experiment`](https://github.com/portia-rs/portia-repl/tree/adr-0002-experiment)
holds it, and from a checkout of the tag it runs with
`cargo run --release -p adr-research --bin 0002-the-repl-s-state-lives-in-the-graph`.

```text
live after the build:             7
live after x, y and z:            10
live after a collection, set x 5: 10
x = 5, y = 15, z = 115
error: no binding named nope
live after tmp:                   11
live after dropping tmp:          10
live after dropping z:            9
x = 7, y = 17
the same under shuffle seeds [Some(0), Some(1), Some(7), Some(42), Some(1099511627776)]
the same with accumulate_mut in a state_loop, under each of them
```

**A node built in a construct sees the event that triggered it**, when it's
built over the stream that fired. `Source::construct`'s doc says so: "what it
builds exists from t on, t included: a hold built over a stream that fires at t
holds that event after t". It doesn't name the case of the construct's own
input shared into the closure, which is how each binding's select is built.
The first law of the router below checks that case: a select built in a
construct over the shared stream takes the event that triggered the
construct, under the plain order and five shuffle seeds. A doc change is
proposed in the handoff note of 2026-11-30.

**Dispatch by key has a denotation, and a filter-backed version meets it.**
`route key s` mints keys with `select_fresh`, and each select is
`filter (λa. key a == Some k) s`. Its laws, as property tests under six orders,
are in Portia's
[`portia/tests/route.rs`](https://github.com/portia-rs/portia/blob/2839bc9a616d6f24d43c310e36e7055af4756a9f/portia/tests/route.rs),
on the `router-laws` branch:

1. a select carries exactly what a filter on its key carries, including at
   the instant it was built
2. each event reaches only its own key's select
3. a dropped select is collected
4. none of it depends on evaluation order

Each of the first three was shown it can fail, by breaking the router on
purpose. The fourth wasn't.

**A timer's own `Input` stays usable while `Env` holds its cell.**
`input_cell` is two nodes, an input and a hold over it. With the hold in `Env`,
the input is reached through it, so the timer's token survives collection
whether the construct anchored it or not. A token whose cell nothing holds is
stale after one collection. A send to a binding dropped from `Env` is a stale
send: `try_pump` returns `Err(Stale)`, and `pump` counts a no-op in a release
build and panics in a debug one, as its doc says. The second part of the same
experiment prints:

```text
round 1: anchored, anchor dropped = 1 Ok(()); never anchored = 1 Ok(())
round 2: anchored, anchor dropped = 2 Ok(()); never anchored = 2 Ok(())
round 3: anchored, anchor dropped = 3 Ok(()); never anchored = 3 Ok(())
live with both ticks:    11
live after dropping one: 9
a tick for the dropped binding, try_pump: Err(Stale)
the other still ticks: 4 Ok(())
a token Env doesn't hold, after a collection: Err(Stale)
the same under shuffle seeds [Some(0), Some(1), Some(7), Some(42), Some(1099511627776)]
```

With `-- pump`, the dropped binding's line is
`a tick for the dropped binding, pump: stale operations 1` in a release build,
and a debug build panics with "portia: a send to a collected input". Checked
2026-12-08.

## Decision

**All of the REPL's state lives in cells.** `Env` is a cell: an
`accumulate_mut`, closed into a `state_loop`, of each binding's record, the
defgraphs, and the names being watched. It's a `State`, so it has no stream
view, and nothing here wants one: a timer's token and a watch's node come out
of the construct, as effects. Commands carry the metadata a binding needs, the
construct emits the whole record, and `Repl` keeps only the graph, the clock,
the watches' listeners and the output buffer. It never reads `Env`.

**Closures only build.** `construct` takes an `FnMut`, and stashing state in
the closure would hide it from the graph and prove nothing. The one exception
is the counter that mints router keys: minting names a consumer, and no cell
depends on it.

**One command stream, dispatched by minted keys.** Commands are `Rc<Command>`
on one shared stream. Each binding calls `select_fresh` once, when it's built,
and stores its key in `Env`. The checker resolves a name to a key by
snapshotting `Env`, and tags the command with it. Keys are ids, not names.

**Minting keys is what keeps the first definition from being built twice.**
A binding's select is built at the instant of the command that creates it, so
it sees that command. But that command can't carry the binding's key, which
doesn't exist until the select mints it, so no event reaches a select at the
instant it's built. Commands are shaped `Define` or `Redefine` because they
carry different things, not to guard against this.

**The router is filter-backed until Portia has one**
([portia#20](https://github.com/portia-rs/portia/issues/20)). The REPL reaches
it only through `route` and `select_fresh`, so Portia's version replaces one
file. The laws in `portia/tests/route.rs` are the contract it has to meet.
There are no duplicate selects until something needs one: minted keys rule them
out, and a consumer that wants several readers of one key shares its select,
narrowed first, so the `Clone` bound and its cost fall on the narrow type rather
than the whole command.

**Values that arrive through a `Command` are routed; values from an
independent source get their own `Input`, held by that source.** It's the
producer of a value that sends it, and only I/O code can send.

- A user input's value arrives inside a line, `(set x 5)`, so the graph is
  already holding it. The input is a hold over its routed sets, with no `Input`
  of its own.

  > **2026-12-27 (after the decision):** an input is a stream now, as record
  > 0003 has it, and the line is `(send x 5)`. The input is its routed sends,
  > shared, and a `hold` over them is a binding of its own. It still has no
  > `Input`.

- A tick's value comes from a timer thread, so each timer gets its own
  `Input<i64>`. The `tick` construct builds an input cell, puts the cell in
  `Env`, and emits the token in a `StartTimer` effect. The driver hands it to
  `Clock::start`, whose signature stays as it is. The construct doesn't anchor
  the token: `Env` is what keeps it alive.

  > **2026-12-27 (after the decision):** a tick is a stream too, so the
  > construct builds an input and a shared stream over it, and `Env` holds
  > that. The rest is as it was.

**The graph decides, and the driver holds the resources.** A timer thread and
a listener are I/O, so they live outside the graph, but whether one starts is
the graph's call. The construct emits a timer's `Input` in `StartTimer`, and a
watched binding's node in `Watch`. `Env` records the watched names, so "already
watching" and "not watching" are checks like any other, and the driver keeps
only a listener handle for each name. A watch is a listener because a listener
is Portia's way out of the graph, and the in-graph alternative costs a rebuild
at every watch.

**The boundary is lines in, effects out.** The driver sends lines to one
`Input<String>`, and each timer thread sends to its own input. The graph emits
a stream of effects: lines to print, errors, timers to start, and listeners to
add and remove.

**The order:**

1. `Env` as a cell, then routing.
2. The checker as free functions over `&Env`, returning what to do instead
   of doing it, then dispatch in a snapshot of `Env`, then the reader over
   lines. `Env` stays plain data that knows nothing of the reader, the
   registry or the commands, and the checker is its client.
3. Ticks as effects carrying their timer's `Input`.
4. Watches recorded in `Env`, with their checks in the checker, and
   performed as listeners.

## Consequences

What this buys:

- `Made`, its slot, the anchors and `InputToken` go away. They only exist
  because the state lives outside.
- A binding dropped from `Env` is collected, which the REPL can't do today.
- Each line is one transaction, with nothing outside the graph deciding what
  happens between its parts.
- The REPL becomes a real workload for Portia's collection, loops, constructs
  and switches, and for the router once it exists.

What it costs:

- **The probe changes under its findings.** The findings note counts the
  `match`es on the parallel enums of the harness tagged `findings-harness`.
  After this, that count describes a different program.

  > **2026-12-19 (after the decision):** the project is no longer a probe.
  > It is the first steps towards a live-editable programming image, developed
  > on its own terms, so the findings note is not updated with new counts and
  > this cost no longer falls on anything.
- **A checker bug poisons the runtime.** Today a panic in the checker is a
  panic in Rust code beside the graph. In a snapshot it poisons the graph.
  The checker is all `Result`s, but `Node::int()`'s `unreachable!` is
  load-bearing in more places.
- **Dispatch costs one filter per binding per command**, and each binding's
  filter clones an `Rc`, until Portia has a router.
- **The graph API loses atomic redefinition of several bindings.** Each
  binding had an `Input<Def>` of its own, so one transaction could send to
  several, and they landed in one instant. Routed, every redefinition is a
  send to the one command input, and a second send to it in one transaction
  panics. The REPL's surface never used this, and `tests/graph_api.rs`, which
  tested it, is dropped. A multi-command form, such as `(do …)`, would bring
  it back with a coalescing command input whose events the router dispatches
  one by one, if one ever earns it.
- **Tests change.** The transcript tests stay as they are, and they're what
  keeps this honest. The helpers in `tests/common` that reach past `Repl` into
  `Graph`, `Made` and `InputToken` go, and every test drives the REPL through
  `Repl`. The harness's `ManualClock` survives, since `Clock::start` doesn't
  change. `tests/unchecked.rs` goes too. It drove the graph past the checks to
  show that a cyclic or a type-changing redefinition poisons the runtime, and
  with lines as the only way in, nothing reaches the graph past the checks. So
  nothing here checks what a checker bug does any more; the two panics are
  Portia's behaviour, and belong in its tests. One test is added: a tick keeps
  ticking after a collection, since only `Env` holds its input. About a dozen
  tests assert exact node counts. Neither `Env` as a cell nor routing changes
  them: a binding is still four nodes, with its select where its `Input<Def>`
  was, and an input still two.
- **A timer outlives its binding unless something stops it.** A tick for a
  binding dropped from `Env` is a send to a collected input, which panics a
  debug build at the next pump. It can't happen yet, since no command drops a
  binding and an input can't be redefined, so `Env` keeps every tick's input
  for good. A command that drops bindings will need a `StopTimer` effect,
  emitted before the input goes.

## Alternatives considered

**Keep the state outside.** It works, and it's the harness the findings came
from. But it uses the graph as a build server, so it can't say anything about
writing a program in Portia.

**Keep the state in the construct's closure.** `construct` takes an `FnMut`, so
`Env` could live in a captured variable. It would technically be inside the
graph, but no cell would hold it, collection couldn't trace it, and nothing
else in the graph could read it. Ruled out by "closures only build."

**A filter per binding over a shared stream of cloned commands.** The obvious
shape. Every command is cloned once per binding,
and dispatch is O(bindings). Kept only as the router's stand-in, with the
commands in an `Rc` so a clone is cheap.

**Route by switching.** A switch can't do this. `switch_stream` picks which
source one consumer reads; it's a dynamic merge. Dispatch needs the dual, a
dynamic demux, where each event picks its consumer. FRP has no value for a
destination, so the demux is expressed by each consumer naming its key once,
which is the router.

**Dispatch by sending to a target found in `Env`.** It has no denotation:
data flows to consumers that name their source, never to a destination read
out of a cell. Splitting the job keeps the ergonomics. Snapshotting `Env`
resolves the name, and the router dispatches by the key.

**Names as keys.** If a name is rebound while a consumer of its old binding is
still alive, two consumers select one name. Minted ids can't collide.

**An affine router that panics on a duplicate select.** A panic in a construct
poisons the graph, and "duplicate" would mean "still in the table," which
depends on whether collection has run. Minting keys makes a duplicate
impossible instead of an error.

**One input for every timer.** Each timer would send `(Key, i64)` to one shared
input, and the counts would join the command stream as sets. It adds a key to
every tick and a trip through the router to reach the one cell that wants the
value, for nothing. Its one advantage is that a tick for a dropped binding
would route nowhere instead of being a stale send, and a `StopTimer` effect
buys the same thing more directly.

**An `Input` for every user input.** The set's value arrives inside a line,
already in the graph, so the graph would have to hand it back out as an effect
for the driver to send. That's a second transaction per set, which breaks one
line being one transaction, and puts the driver back in charge of when a set
lands.

**Watches as a switched merge inside the graph.** A construct rebuilds a merge
of the watched bindings' steps at each watch and unwatch, and a
`switch_stream` follows the newest merge. It would take the last listeners out
of the driver, and turn watch output into lines to print.

Two things count against it. Portia has no merge whose inputs change
incrementally ([portia#19](https://github.com/portia-rs/portia/issues/19)), so
every watch and unwatch builds the whole merge again, O(n) nodes for n watches,
where a listener costs one. And the obvious way to print a watch's current
value doesn't work. A merge of each binding's `steps_with_current` would carry
it, but `switch_stream` moves to a new stream only at the commit of the instant
that built it, as its doc says, and `steps_with_current` fires in that instant,
before the move, so the value is lost. The construct would have to `sample` the
new binding and emit its line beside the merge, with `steps` in the merge
instead.

All of that buys two pure checks, which recording watches in `Env` buys anyway.
If Portia gains an incremental merge, this is worth asking again.

**Wait for Portia's router.** The REPL doesn't need O(1) dispatch to be
restructured, and the filter-backed `route` gives it the same shape. The two
go ahead as separate tracks.
