# 0003 -- A language runtime that hosts specialise with preludes

<details>
<summary><strong>Status:</strong> Drafted 2026-12-11</summary>

| Date | Transition |
| --- | --- |
| 2026-12-11 | Drafted |

</details>

## Context

The REPL was a probe: can `construct` carry live rewiring of a running,
strongly typed graph, and is it ergonomic to do so? The findings are a note in
the RFD repository, made from the harness tagged
[`findings-harness`](https://github.com/portia-rs/portia-repl/tree/findings-harness),
and [record 0002](0002-the-repl-s-state-lives-in-the-graph.md) has since moved
the REPL's state into the graph. The probe is finished.

What comes next is a game whose players write the programs. It needs a language
to write them in and a runtime to run them, and the REPL is the nearest thing to
both. As it stands it can't carry them:

- Its types are closed: `Int`, `Bool` and `Str`, in parallel enums kept on
  purpose so the friction shows.
- Its functions are a static registry of Rust functions. `defgraph` names a body
  of graph building, but nobody can write a function.
- Every function application is a node of its own.

The game asks for things the REPL never had to think about:

- **Determinism.** The same program, inputs and seed give the same result, so a
  run can be replayed, compared and shared.
- **Metered computation.** A player's loop mustn't freeze the graph, and what a
  program costs to run is part of the game, so the metering is game state.
- **One program, many instances.** The game runs a player's program in many
  places at once.
- **Edits arrive late.** An edit reaches each instance after a delay, so several
  versions of one program run at the same time.
- **Inspection.** A player can look at any signal, and trace why a value came
  out the way it did.
- **Untrusted code.** Players can share programs, so the runtime runs code
  nobody here wrote.

The text REPL isn't going away. It stays as a host of its own, with a different
environment: a command line, timers and watches.

**Most of the time is in the nodes, not in what they run.** Making the language
fast is a goal, and compiling hot, unchanging code was the first idea, so the
first question was where the time goes.
[`0003-a-language-runtime-that-hosts-specialise-with-preludes`](../experiments/src/bin/0003-a-language-runtime-that-hosts-specialise-with-preludes.rs)
adds 1 to an input n times, built four ways, and times a send: a node per
addition, the way the REPL builds a definition today; one node that walks an
expression tree of the additions; one node running the tree compiled to nested
closures; and one node adding n in a single step, which is as fast as compiled
code could make the node. Each row is the median of five runs of 200,000 sends.
From the repository root it runs with
`cargo run --release -p adr-research --bin 0003-a-language-runtime-that-hosts-specialise-with-preludes`.
Measured 2026-12-11 against `portia 0.0.1`, with rustc 1.97.0
(2d8144b78 2026-07-07), on four cores of an Intel Xeon at 2.10 GHz:

```text
input and listener only      52 ns/send

                              n=1     n=10    n=100
n nodes                     75 ns   323 ns  3088 ns
1 node, tree-walk           77 ns   102 ns   322 ns
1 node, closures            82 ns   140 ns   625 ns
1 node, native              74 ns    73 ns    73 ns
```

A node costs about 30 ns, and an addition walked in a tree about 2.5 ns. At
n=10, one node for the ten additions is three times as fast as ten nodes, and
compiling it makes it about 1.4 times as fast again. At n=100 the factors are 10
and 4. Compiling the body of a node that stays a node saves the 2.5 ns of each
operation, and never the 30 ns of the node. Closures were slower than walking
the tree, twice as slow at n=100. Over three runs, the n=1 column and the
closures row moved by up to 55 ns, more than the n=1 cells differ from each
other. The shape didn't move.

## Decision

**The probe is finished, and the repository grows past it.** The findings stand
at `findings-harness`, and the history keeps the rest. Friction is no longer
something to keep for the sake of showing it.

**One runtime and one language, specialised by each host's prelude.** A prelude
is what a host offers the language: native functions, inputs and effects. The
text REPL is one host and the game another. Neither is the runtime: its prelude
is what makes the game's runtime the game's, and the REPL's is what makes it a
REPL.

**Two preludes from the start.** The game has no code yet, and an API with one
real user takes that user's shape. Beside the REPL's prelude, the tests get a
small game-shaped one: a few records, a native function over them, and a budget
drawn from a pool that is a cell. The seam has two users from its first commit.

**Values are structural.** The language's values are integers, floats,
booleans, strings, records and lists. A prelude adds functions, inputs and
effects, never types. Hashing code, sending it between instances, replaying a
run and inspecting a value then work for every value without a host's help. A
host with a native thing to hand the language models it as a record, or as an
id into a table the host keeps.

**Functions are pure from outside.** Inside a call there are `let`, loops and
mutable locals, and none of it survives the call. State that has to outlive a
step is a cell, where the graph can see it, inspection can show it and replay
can restore it.

**Every call is metered: a limit goes in, and what it used comes out.** What a
call costs is part of the language's semantics, the same in every tier, not a
measurement of whichever tier ran it. A native function declares its cost along
with its signature. Where the limit comes from is the prelude's business: a
fixed cap in the REPL, and in the game a pool that is itself a cell, which makes
the pool a loop in the graph.

**A function's node has two outputs: its value, and a stream of errors.** A call
that runs out of budget, or fails any other way, emits an error, and the value
stays what it was. A new version whose first call fails is refused, and the
version before it keeps running: the binding's hold doesn't take the
definition. A new function whose first call fails is refused outright, like a
type error.

**Code is identified by its content, and names are bound in a namespace.** A
namespace maps names to versions. The REPL has one, and the game one for each
instance. Callers follow a name, as dependents follow a binding's switch today,
and every call records the version that ran, so replay and inspection stay
exact. An edit is a patch to a namespace, and it carries its code, since whoever
sends it can't know what the receiver already holds.

**Nobody can tell the tiers apart.** Every tier gives the same values, bit for
bit and floats included, spends the same budget and emits the same errors. For
floats that means no fused multiply-add, no reassociation, and one
implementation of each transcendental function, shared by every tier.

**The interpreter is permanent.** It's the reference semantics and the tier
compiled code falls back to. And because a run is deterministic, it's the tier
inspection replays history in, with every intermediate value showing. It's
written as the language's definition, not as a step towards a compiler.

**The order:**

1. The prelude seam and the value model.
2. The language and its interpreter, with metering and determinism built in from
   the first commit. Both are much harder to add later.
3. Fusion within a definition: one node for the whole expression, in place of a
   node per application. A definition's tree never changes, since a
   redefinition builds a new one, so this needs no invalidation. Fusing across
   bindings means undoing the fusion when one of them is redefined, and keeping
   each binding a cell for watches and dependents, so it waits until a workload
   asks for it.
4. A workload from the game, to find out what is actually hot.
5. Compiling, checked against the interpreter for the same values, the same
   budget spent and the same errors.

Compiling comes last because the time is in the nodes, and because nothing is
known to be hot until the game has programs.

## Consequences

What this buys:

- The game gets a runtime without forking one, and the REPL stays useful as the
  place the language is tried out and tested.
- Tiering stays a question about Portia. Swapping a function's implementation
  for an equivalent one is a redefinition, which the REPL already does through
  `construct`. The question is whether anything observable changes when it
  happens.
- With structural values and code identified by content, sending a program
  between instances, replaying a run and inspecting a value all come from the
  value model.
- With metering in the semantics, a player's infinite loop costs an error event
  rather than the graph.

What it costs:

- **Determinism costs speed.** No fused multiply-add, and a shared
  implementation of each transcendental function, are slower than what the
  platform offers. Every loop and call pays for a budget check, in every tier,
  and compiled code can't skip it.
- **An error stream on every function's node is more nodes**, on top of the
  cost the measurement says is the expensive one. Fusion is what wins them back.
- **A version can be refused in one namespace and accepted in another.** Its
  first call runs against that namespace's own inputs, so one edit can fail on
  arrival at one instance and run at the next.
- **An edit changes what its callers do without changing them.** When `score`
  changes, `rank`, which calls it, does something different while its own code
  stays the same. The recorded version is how a player finds out why.
- **No opaque host types.** A host whose native thing doesn't fit a record keeps
  it in a table and hands the language an id.
- **The REPL's surface changes.** The parallel enums go, and the count the
  findings note made of their `match`es describes the tagged harness, as it has
  since 0002.
- **Untrusted code meets a code generator.** Once programs are compiled, a bug
  in the code generator is a hole in memory safety that any shared program can
  reach. Step 5 has to answer for it.

## Alternatives considered

**Make the REPL the game's runtime.** One host instead of two. But the game's
environment would leak into the language, and nothing would check that the
language works without it. Turned down for the same reason the tests get a
second prelude.

**Fork the REPL into the game.** Each would own a copy of the language. The
copies would drift, and every tier would be built twice.

**Compile first.** The first idea. Compiling a node's body saves the cheap part
of its cost, and compiling without fusion keeps the expensive part. The
interpreter is needed anyway, as the definition and for inspection, so building
it first throws nothing away.

**Closures as a middle tier.** Compiling the tree to nested closures is the
usual advice for a faster interpreter, and here it was slower than walking the
tree. That's one shape on one machine, so it isn't ruled out, but it has to earn
its place against a measurement before it gets one.

**State that survives a call.** It's convenient, and it's state the graph can't
see: inspection can't show it, replay can't restore it, and collection can't
trace it. FRP already has `accumulate` for state across steps.

**Running out of budget as a panic, or as a silent default.** A panic in a cell
poisons the runtime, and a silent default hides the failure from the person who
has to fix it. An error event does neither.

**A function's value as an `Option` or a `Result`**, instead of refusing a
failed first call. It's more honest about a call that failed, but every
consumer has to handle the missing value at every step, for a case that
refusing confines to the moment a version arrives.

**Callers pinned to the version they were written against.** Calls would name
versions rather than names, so an edit to `score` would have to send a new
`rank` too, and a new version of everything that calls `rank`, all the way up.
Following names and recording what ran keeps replay exact without that.

**Opaque host types.** Each would need its host's help to hash, serialise, show
and replay. Not turned down for good: if a host shows a need the table and its
ids can't meet, this is worth asking again.

## Open questions

**Whether the REPL's total arithmetic stays.** Arithmetic wraps, and `div 0` and
`mod 0` are 0, because a panic poisons the runtime. With an error stream on
every function, they could be errors instead.

**Floats across machines.** The rules above make the tiers agree on one machine.
Results compared between machines, as shared and competing programs would be,
need them to hold across platforms too, which is a stronger promise.

**The compiling backend.** Our own code generator on Cranelift, or compiling to
WebAssembly and running it in a sandboxing runtime. The second brings metering,
NaN canonicalisation and a sandbox with it, at the price of fitting records and
lists into linear memory, and of a call across the boundary that nobody here has
measured. Step 5 decides, against a workload.

**What's hot.** Unknown until the game has programs, which is why step 4 is
there.

**How the game depends on this.** The library and the REPL binary are one
package now. Whether the runtime becomes a crate of its own, and under what
name, waits until the game first depends on it.
