# CLAUDE.md

This file provides guidance to Claude Code (claude.ai/code) when working with
code in this repository.

## The project

A typed binding REPL over one running [Portia](https://github.com/portia-rs/portia)
graph, built on the published `portia = "0.0.1"`. [`README.md`](README.md) says
what it is; the `//!` doc on `src/lib.rs` owns the command language.

### Commands

```shell
cargo test --workspace                 # gate; everything, experiments included
cargo test --test rebinding            # one file in tests/
cargo test --test rebinding <name>     # one test
cargo fmt --check                      # gate
cargo clippy --workspace --all-targets -- -D warnings   # gate
RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps --document-private-items   # gate
cargo +RUST_VERSION test --workspace --locked   # gate; rust-version in Cargo.toml
cargo run                              # interactive; (help) lists the commands
cargo run < fizzbuzz.portia            # the FizzBuzz demo, piped
```

The gates are owned by
[`CONTRIBUTING.md`](CONTRIBUTING.md#checks). They build on the host, on the
toolchain `rust-toolchain.toml` pins.

### How a line moves

All of the REPL's state lives in the graph.
[Record 0002](docs/decisions/records/0002-the-repl-s-state-lives-in-the-graph.md)
argues why, and each module's `//!` doc owns its part of the detail. This is the
map:

1. The driver (`main.rs`) hands a line to `Repl::run`, which sends it to the
   graph's one `Input<String>`.
2. In a snapshot of `Env` (`env.rs`), `interpret` reads the line (`read.rs`)
   and checks it (`check.rs`). Each check is a free function of `&Env`. The
   result is a `Command` or an `Effect`, never both.
3. Commands go onto one shared stream. Minted keys (`route.rs`) dispatch each
   one to the root construct, or to the binding it sends to or redefines
   (`graph.rs`).
4. What the construct built folds back into `Env` through `accumulate_mut`, in
   a `state_loop`.
5. Effects come out on one stream, and `Repl::perform` (`repl.rs`) does them:
   it prints, starts timers (`clock.rs`), and adds and removes watch listeners.

The functions a `fn` can call are in `registry.rs`, with the user's `defn`s in
`Env`, and `func.rs`
evaluates a `fn`'s body. The types are in `ty.rs`: the parallel enums `Type`
and `Value`, and `NodeType`, a cell or a stream of a `Type`.

### Invariants

Each one spans files and has an owner. Read the owner before you change what
it covers.

- **Closures only build.** State goes in a cell, never in a construct's
  captured variables. Owner: 0002, Decision.
- **`Repl` never reads `Env`.** It holds only the graph, the clock, the watch
  listeners and the output. Owner: 0002, `repl.rs`.
- **Registry functions are total.** A panic in a cell's function poisons the
  runtime. Owner: `registry.rs`.
- **A line gives a `Command` or an `Effect`, never both.** The effects a
  command's construct emits join the line's on one stream through an
  `or_else`, which would drop one of two firing in the same instant. Owner:
  `split` in `interpret.rs`.
- **A match on `Type` or `Value` names every arm**, so a new type is a
  compile error wherever it's needed. `ty.rs` lints itself for this; elsewhere
  it's on you. Owner: `ty.rs`.
- **Every panic in `src/` states its reason** in an
  `#[expect(clippy::…, reason = "…")]` naming the invariant it relies on. Tests
  are exempt. Owner: `CONTRIBUTING.md#panics-state-their-reason`.
- **`route.rs` stands in for Portia's router**
  ([portia#20](https://github.com/portia-rs/portia/issues/20)). The REPL
  reaches it only through `Router::new` and `select_fresh`, so it can be
  swapped out. Owner: `route.rs`.
- **Tests drive the REPL through `Repl` alone**, as transcripts in
  `tests/common`. `ManualClock` fires ticks, and shuffle seeds show that output
  doesn't depend on evaluation order. Owner: 0002, Consequences.
- **Many tests assert exact live-node counts.** A change to how many nodes a
  binding takes breaks them by design. Owner: 0002, Consequences.

## Conventions

### Conventions have an owner

Every convention in this repository is owned by one document, and the rest are
restatements. The ADR rules are owned by
[`docs/decisions/README.md`](docs/decisions/README.md); what appears here and in
[`CONTRIBUTING.md`](CONTRIBUTING.md) restates it. Change the owner first, then
every restatement. A restatement that has fallen behind is worse than none,
because it is read with the same confidence as the owner.

Anything normative -- a convention, a gate, a process, anything that changes
what someone does -- has to reach `CONTRIBUTING.md`. Write it there for a human
contributor and here for an agent where the register differs, but never
introduce a rule here that a contributor reading only `CONTRIBUTING.md` would
miss. A rule sequestered in an agent's briefing is a rule the people doing the
work never saw.

### Architecture decision records

Decision records live in [`docs/decisions/records/`](docs/decisions/records/),
one per file, `NNNN-kebab-case-title.md`. They are **living documents** --
edited to stay current rather than frozen on acceptance, because git is the log
and the document is the projection. New information goes in as a **dated
addition marked as arriving after the decision**, never as a silent revision of
the original reasoning. A record whose last row is still `Drafted` is exempt --
it has not made a decision yet, so edit it freely without dating anything, and
the test is the status row rather than whether a pull request is open. Read the
directory as the current state of this repository's decisions.
[`0001-recording-important-decisions.md`](docs/decisions/records/0001-recording-important-decisions.md)
argues for all of it; [`README.md`](docs/decisions/README.md) one level up has
the rules, and where a conflict or trade-off came up it belongs in the section
it concerns rather than a changelog at the bottom.

A record's status is a **dated transition log** in a collapsed `<details>` block
at the top of the file, with the current state in the `<summary>` line:

```markdown
<details>
<summary><strong>Status:</strong> Implemented 2026-11-03</summary>

| Date | Transition |
| --- | --- |
| 2026-09-10 | Drafted |
| 2026-09-24 | Accepted |
| 2026-11-03 | Implemented |

</details>
```

Transitions are `Drafted` (replacing a separate `Date` field), `Accepted` (a
commit before the record's PR merges), `Implemented` (the PR that finishes the
work), `Superseded by NNNN`, and `Deprecated`. The last row is the current state
and the summary restates it.

Two things the log is **not**. It is not an edit log -- only state transitions go
in it, and changes to a record's content are dated additions in the body next to
the reasoning they concern. It is not a changelog at the bottom -- it records
state, never reasoning, which is what keeps it consistent with writing conflicts
and trade-offs into the section they belong to. A row that wants a sentence of
explanation means that sentence belongs in the body.

Editing versus superseding: edit while the decision is still the decision; write
a new record when someone following the old one would now do the wrong thing.
Mechanically -- if the change can be a dated addition it is an edit; if it means
deleting a claim someone may have acted on, the old claim earns its own record.

**Any code that produces concrete data used in the argumentation of an ADR must
be committed somewhere a reader can run it** -- a number quoted in an ADR has to
be re-derivable from a checkout, or the record is asserting rather than arguing.
Which of two homes depends on one question -- can a reader run it from a share
link?

- **Needs this project's code** → the sub-project at
  [`docs/decisions/experiments/`](docs/decisions/experiments/), as an entry
  point named after the record (`0001-some-decision`), run with the command its
  README names. A dependency added there goes through the same checks as the
  rest of the repository; not publishing it is no reason to skip that.
- **Needs anything else the playground cannot run** → the same sub-project, on
  the same terms. Most often a dependency the service does not carry: what a
  playground can run is a property of the named service, not of the language, so
  judge it per experiment. Take this route because the playground cannot run the
  thing, not because adding a dependency locally is quicker. The dependency
  leaves when the experiment does -- struck from the manifest in the same commit
  on the delete exit, deliberately adopted as a permanent dependency of the
  benchmark or test suite on the promote exit.
- **Needs only what the playground can run** (the toolchain, its standard
  library, and any dependency the service supplies) → a share link on the
  playground named in `docs/decisions/README.md`, recorded in the ADR. This is
  also the only route for a build-time experiment: a case that must *fail* to
  compile or type-check cannot be an experiment entry point, because a
  sub-project that does not build breaks the project's build. If the README
  names no playground, everything that builds goes in `experiments/`, and a
  must-fail case is recorded in the ADR as the four parts below with the
  provenance line cut to `TOOL VERSION (released DATE)` and no link -- as is a
  must-fail case needing something the playground cannot supply.

**Develop the experiment locally and mint the link last.** Run it with the
local toolchain against a file in your scratch directory until it produces the
result the record will quote, and only then create the share link. Never mint
one to find out what happens, and never rework an experiment after minting --
the superseded links stay live and nobody can collect them. **At most one share
link a minute**; if a record needs more than that, ask the user to mint them
rather than minting them faster.

A playground record is four parts in a fixed order: a bolded label saying what
it demonstrates, the source in a code block, its output in a `text` block, and a
provenance line as a blockquote beneath them --

```text
> TOOL VERSION (released DATE) - output checked DATE - [PLAYGROUND](URL)
```

Keep the fences bare; the blockquote is only the provenance line, which renders
muted. Both dates are load-bearing: the released date belongs to the toolchain
that produced the quoted output, the checked date is when the link was last
confirmed to still produce it. **The version stamp is required and is checked in
review** -- a link that names a channel rather than a version drifts, and
without the stamp a reader cannot tell whether the toolchain moved or the record
was wrong. `docs/decisions/README.md` has the skeleton.

An experiment is maintained while the decision it serves is still being argued
or built, and leaves the moment that decision is done -- which the record dates
exactly, in the `Implemented` row of its status log, or in the `Deprecated` row
if the decision was withdrawn rather than built. It goes by one of two exits --
**deleted** (it measured internals the ADR replaced; an entry point that no
longer builds is deleted, not repaired, and the ADR cites the commit that
produced its numbers) or **promoted** (it still answers a live question, so it
stopped being research: a measurement worth re-running moves to the benchmark
suite, a property we promise moves to the test suite). It never lingers.

So do not fix up an experiment that the project's checks break on without first
checking whether its record has logged `Implemented` or `Deprecated`; most
records argue for changing the internals the experiment was measuring, and
breaking is the expected end of its life. The sub-project is a staging area,
not an archive, and should trend toward empty.

### Research is evidence, not a test

**Do not write tests to motivate an ADR.** A test written against the structure
an ADR exists to replace has to be rewritten when the change lands: it guarded
nothing and only enlarged the diff. Support the argument with an experiment in
`docs/decisions/experiments/`, and let the existing suite keep checking that
behaviour did not change while the internals did.

[`CONTRIBUTING.md`](CONTRIBUTING.md) states this for human contributors, and
carries process that never appears here. Read it before changing how anything
in this repository is done -- it is not a restatement of this file, and treating
it as one is how a convention ends up in only one of the two.
