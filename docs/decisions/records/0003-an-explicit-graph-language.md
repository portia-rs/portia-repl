# 0003 -- An explicit graph language

<details>
<summary><strong>Status:</strong> Drafted 2026-12-20</summary>

| Date | Transition |
| --- | --- |
| 2026-12-20 | Drafted |

</details>

## Context

The REPL can only describe cells, and it describes them implicitly. Every
registry function is a node: `(add x 1)` is a `lift` over two cells, `(neg x)`
is a `map_cell`, and nothing in the language says so. An input is an input cell
whose type comes from its literal, `(input x 0)`. There are no streams, no
`hold`, and no way to write a function.

The REPL is growing into **Avrana**, a visual editor for FRP. An editor draws
every node, and a user can select any part of one: its function, its initial
value, any of its inputs. So the language has to describe Portia's graph
directly, and has to keep every part of a node somewhere it can be found
again, whether or not the user gave it a name.

Three things push on this beyond what the REPL needs today.

**Streams need functions as arguments.** `map`, `filter`, `snapshot`,
`accumulate`, and `merge` with a combiner all take a function. Once `map` is
explicit, `add` stops being a graph operation and becomes a value-level
function that runs inside a node. There are two languages: graph expressions,
which make nodes, and value expressions, which run inside them. Adding streams
first would mean deciding whether `(add s 1)` implicitly maps over a stream,
and then taking that back.

**A value that's only read once still has to live somewhere.** `hold` and
`accumulate` take an initial value, which Portia reads when the node is built
and never again. In a program with source code, the value lives in the
source. The REPL has no source, only the definitions that were sent, so once
the initial value is built into a node and the node moves on, nothing can get
back to it. A redefinition that wants to reset a hold to where it started has
nothing to reset it to.

**Whatever the language puts in a node is what's expensive to refactor
later.** The representation of a node -- what's a cell, what's typed in Rust,
what's switched -- is the one part that every later command builds on.

The experiment
[`0003-an-explicit-graph-language`](../experiments/src/bin/0003-an-explicit-graph-language/main.rs)
has three parts, and each is quoted below. From the repository root, all three
run with
`cargo run --release -p adr-research --bin 0003-an-explicit-graph-language`,
and `-- node-cost`, `-- rebuild` or `-- loops` after it runs one. The first two
were run 2026-12-20 and `loops` 2026-12-27, against `portia 0.0.1`, with rustc
1.100.1 (20ddd0171 2026-11-25), on an AMD Ryzen 9 5950X.

**Most of the time is in the nodes, not in what they run.**
[`node_cost`](../experiments/src/bin/0003-an-explicit-graph-language/node_cost.rs)
adds 1 to an input n times, built four ways, and times a send: a node per
addition, the way the REPL builds a definition today; one node that walks an
expression tree of the additions; one node running the tree compiled to nested
closures; and one node adding n in a single step, which is as fast as compiled
code could make the node. Each row is the median of five runs of 200,000 sends,
and the run asserts that every build did the same work.

```text
input and listener only      57 ns/send

                              n=1     n=10    n=100
n nodes                     82 ns   341 ns  3512 ns
1 node, tree-walk           84 ns    93 ns   264 ns
1 node, closures            86 ns   118 ns   742 ns
1 node, native              89 ns    89 ns    89 ns
```

A node costs about 35 ns, and an addition walked in a tree about 2 ns. At
n=10, one node for the ten additions is 3.7 times as fast as ten nodes, and at
n=100, 13 times. Compiling the tree to closures was slower than walking it.
An explicit `lift` or `map` whose body is a value expression is the
tree-walking node, where today's implicit lift is the node per function. The
value language here is the first slice of the language the earlier draft of a
node language argued for, not a stopgap.

**Rebuilding a binding with `sample` matches a switch per slot when the edit is
alone in its transaction.**
[`rebuild`](../experiments/src/bin/0003-an-explicit-graph-language/rebuild.rs)
moves a named `hold`'s input from a stream `a` to a stream `b` two ways. The
**slot switch** puts a `switch_stream` on the hold's input and sends `b` into
it, and the hold is never rebuilt. That's a switch on every edge. The
**rebuild** builds the binding the way the REPL builds every binding today, a
`switch_cell` over a hold of cells, and the swap is a `construct` that builds a
fresh hold over `b` starting from a `sample` of the old one. Each scenario is a
list of instants, each instant one transaction.

```text
one send per instant: DIFFER
  instants      [A(1)] [A(2)] [Swap] [B(10)] [A(3)] [B(20)]
  slot switch   [0, 1, 2, 10, 20]
  rebuild       [0, 1, 2, 2, 10, 20]
the swap with an event on a: DIFFER
  instants      [A(1)] [Swap A(2)] [B(10)]
  slot switch   [0, 1, 2, 10]
  rebuild       [0, 1, 1, 10]
the swap with an event on b: DIFFER
  instants      [A(1)] [Swap B(10)] [B(20)]
  slot switch   [0, 1, 20]
  rebuild       [0, 1, 10, 20]
the swap with events on both: DIFFER
  instants      [A(1)] [Swap A(2) B(10)] [B(20)]
  slot switch   [0, 1, 2, 20]
  rebuild       [0, 1, 10, 20]
```

With the swap alone in its instant, the values agree. The rebuild steps once
more, to an equal value, because `switch_cell` steps whenever it moves to a
new cell.

With an event in the same instant, the two disagree about when the edit
applies. The slot switch applies it from the next instant, as Sodium's switch
does, so the old input's simultaneous event lands and the new input's is
dropped. The rebuild applies it in this instant: the new hold catches the new
input's event, and the old input's is lost, because `sample` reads the value
at the start of the transaction and the old hold has been abandoned. Each
loses one simultaneous event, from opposite sides. Neither is lossless, so
it's a choice of when an edit takes effect, not a capability one has and the
other lacks.

**A `hold` can read itself, through a `snapshot`.**
[`loops`](../experiments/src/bin/0003-an-explicit-graph-language/loops.rs)
builds bindings the way the REPL does, and closes a loop two ways. In the first,
`c` is `(hold (snapshot (fn [e c] (add e c)) s c) 0)`, which names itself, and
is then redefined to subtract, starting from `(sample c)`. In the second, `c`
holds `s`, `t` snapshots `c`, and `c` is redefined to hold `t`.

```text
c names itself, then is redefined: agree
  seen          [0, 1, 3, 6, 6, 5, 3]
  called for    [0, 1, 3, 6, 6, 5, 3]
a redefinition closes the loop through t: agree
  seen          [0, 5, 5, 6, 8]
  called for    [0, 5, 5, 6, 8]
```

A `snapshot` reads its cell's value from the start of the transaction, so
nothing in the loop waits on itself. The loop goes through the binding's
switch, and survives a redefinition of either kind.

## Decision

**The language describes Portia's graph, and nothing is implicit.** Graph
expressions make nodes and value expressions run inside them. `map`, `lift`,
`filter`, `snapshot`, `hold` and `merge` are written out.
`(def y (add x 1))` is no longer a `lift`; it's a type error, since `add` is a
value function and `x` is a cell. It's written `(def y (lift (fn [a] (add a 1)) x))`.

**Inputs are streams, with their type written out.** `(input x Int)`. A stream
has no current value, so there's no literal to give the type. A cell comes from
`hold`: `(def c (hold x 0))`. The initial value is a literal, `(sample d)` or
`(default d)`, and no other expression, since a cell there would read as
something the `hold` follows. `(send x 5)` sends an event; it was `set`, which
no longer says what it does, since nothing is set. `(watch s)` on a stream
prints only when it fires, with nothing to print now.

**A tick is an input, so it's a stream too.** `(tick t 1000)` fires 1, 2, 3,
and `(hold t 0)` is a cell of the count. A stream has no count to hand over, so
a hold made while the timer is running starts from its own initial value, not
from where the timer has got to. Holding the tick from the start is how to keep
the count.

**Lambdas are syntax in a combinator's function slot**, not values:
`(map (fn [x] (mul x 2)) s)`. Function types never enter `Type`, so the type
system stays first-order.

**Every combinator takes its function first.** `lift` has to, since it takes
any number of cells, so the rest follow it: one rule to learn and to document.
`(lift (fn [a b] (add a (mul a b))) x y)` maps `x` to `a` and `y` to `b`. The
arguments are graph expressions, so a literal or another `lift` can be one:
`(lift (fn [a n] (mod a n)) x 3)` passes 3 as a constant cell. A value written
in the body is part of the function; a value passed as an argument is a slot
of its own. **A lambda's body sees only its parameters.** A binding named in
it is an error, since it's a cell; it's passed as an argument instead. **`defn` names a value-level function**:
`(defn word [x n w] (if (eq (mod x n) 0) w ""))`. `defgraph` stays, for a body
of graph building.

**A form that others can build is left out.** `accumulate` is a `hold` over a
`snapshot` of itself, so the language has no `accumulate`. The same goes for
the rest:

| Left out | Written as |
| --- | --- |
| `accumulate` | `(def c (hold (snapshot (fn [e c] …) s c) 0))` |
| `scan` | the same `hold`, and a second `snapshot` for what it emits |
| `or_else` | `(merge (fn [a b] a) s t)` |
| `gate` | `(filter (fn [e open] open) s g)` |
| `once` | a `hold` of a flag, and a `filter` that reads it |

`snapshot` and `filter` take cells after their stream, as many as `lift` does,
and pass their values to the function after the event. For `filter` that isn't
only convenience: with no pairs in the language, a filter that saw only the
event couldn't be made to depend on a cell, so neither `gate` nor `once` could
be built. `map` is the exception. It's a `snapshot` of no cells, and it stays,
because that's an odd way to write the most common combinator there is.

**Every slot of a node is a cell.** A node's function slot and its initial-value
slot are cells, named or not. The user doesn't name them because they didn't
create them explicitly, but they exist so the value survives the build, and so
a later edit can find it. An input slot needs no cell of its own: it reads the
upstream binding's switch.

**Functions are `Cell<Fn>`.** A lambda's cell is constant, since nothing can
name it yet. A `defn`'s cell is what makes redefining it reach every function
that calls it without rebuilding any of them: a lambda's cell links in each
`defn` it calls with a `lift` over the two cells. One `lift` over every callee
would stop at Portia's six cells, and a chain of them doesn't stop. It costs a
node per callee.

Because nothing is rebuilt, a `hold` fed by a caller keeps its state when the
`defn` is redefined, with no `sample`. Redefining the binding itself is what
needs one.

**A function slot takes a `defn` or a registry function by name.** In
`(lift word x 3 "Fizz")` the slot is the `defn`'s own cell, with no lambda in
between, so it isn't sugar. `(merge add s t)` is closer to it, since a registry
function has no cell and gets a constant one. It's allowed because a name that
works there for `word` and not for `add` would be one more thing to explain.
Function types still never enter `Type`: the slot is syntax, and nothing else
takes a function.

**`(sample c)` is c's current value, and `(default c)` is the value in c's
initial-value slot.** A redefinition of a `hold` chooses:

```text
(def c (hold s (sample c)))   ; keep its state
(def c (hold s (default c)))  ; reset to where it started
(def c (hold s 0))            ; redefine with any desired initial value
```

`default` means the initial-value slot, not "the first value c ever had". Once
a slot can be edited, those drift apart. A `hold` built from `(sample d)`
holds d's value at that moment, not a link to d, and `default` returns that
value. `(default c)` where c has no initial-value slot, such as a `lift`, is
a type error.

**`sample` is a read, not an edge.** `(def c (hold s (sample c)))` names c in
its own redefinition, and the cycle check lets it through.

**A `snapshot`'s or a `filter`'s cell is a read too.** They take the cell's
value from the start of the transaction, so the cycle check doesn't follow them
to their cells. That's what makes a loop legal, and it's the only way to make
one: a loop has to get from a cell back to a stream, and only these do that. A
`hold` can name itself in its first definition, since its initial value gives
its type. A `lift` that names itself is still a cycle.

**Values are erased inside the graph and typed outside it.** Cells and streams
carry a `Value` enum, and the checker types every expression statically. A
function is a tree-walked closure over `&[Value]`. `Node`'s per-type arms
collapse into a cell or a stream of `Value`. `Type` stays `Value`'s parallel
enum, and a graph expression's type is a pair: a cell or a stream, and the
`Type` it carries. A new value type is then one arm in each, not one for cells
and one for streams. A variadic `lift` uses Portia's
tuple `lift`, which takes 2 to 6 cells, so 5 arguments and the function cell.
Past that, it would be a balanced tree of lifts collecting into a list, applied
once at the root. That's deferred: a combinator reads at most five cells, and
says so, until something needs more.

**Functions are strongly typed, and the types flow between a function and the
cells it's wired to.** A lambda's parameter types come from the stream or cells
it's applied over. A `defn`'s are inferred from its body, by unification with
no generalization. Where the body doesn't pin them, as in `(defn same [a b] (eq
a b))`, since `eq` is defined on both `Int` and `Str`, it's an error asking for
an annotation, which is `(defn same [(a Int) b] …)`: the parameter's name and
then its type, as in `(input x Int)`, on as many parameters as need it. Callers
are checked against a `defn`'s type, so while anything calls it a redefinition
keeps that type. Its new body is checked against the types it had, and needs no
annotation even if it wouldn't decide them alone. With no callers there's
nothing to protect, and a redefinition can change the type. A slot's type is
fixed when the node is built, so anything later put in it is checked against
that type, as redefinition is today.

**No recursion among `defn`s.** A `defn` that calls itself, directly or through
others, would be a cycle of function cells. It's refused, like a cyclic
binding.

**A binding is a switch, and a slot is not.** Every binding is a
`switch_cell` over a hold of its current definition, as now, or a
`switch_stream` for a stream. Consumers name the switch. Changing any part of
a binding rebuilds it, and its stateful nodes carry their state with `sample`.
There's no switch per slot.

**Edits are alone in their transaction, and an edit applies in the instant it's
made.** That's the rebuild's behaviour, measured above. One line is one
transaction, and a timer sends in its own, so the REPL keeps it today. Avrana
is expected to keep it too: an edit and an event in one transaction is not
something either should ever do.

**A stateful node is a binding of its own.** In `(def y (map … (hold s 0)))`,
the `hold` has no name. Rebuilding `y` would reset it, with no name to
`sample`. So it's refused, and the user writes the `hold` as a binding.

## Consequences

What this buys:

- A function application is one node, where it was a node per registry
  function. FizzBuzz's `out` is one `lift` with the whole body inside.
- A `defn` redefined reaches every caller, with no rebuild and no search for
  callers.
- An initial value is never lost, so `default` can reset a node without anyone
  having named the constant.
- The parallel `Node` enum goes, and with it the matches that name every arm
  to unwrap a typed cell.
- The REPL describes the same graph Avrana will draw, so the editor and the
  REPL can be two views of one program.

What it costs:

- **The language changes under every test.** The transcripts change, and so do
  the exact live-node counts many tests assert: a binding's definition is fewer
  nodes, and every slot cell is one more. FizzBuzz is rewritten.
- **The parallel enums invariant changes meaning.** `Type` stays parallel and
  `Node` doesn't, so `ty.rs`'s lint covers less. The owner and every
  restatement of that invariant, in `CLAUDE.md` and `CONTRIBUTING.md`, change
  when this is implemented.
- **The tree-walker is a new place to panic.** A wrong `Value` arm is a checker
  bug, and it poisons the runtime, as `Node::int()`'s does now. The walker
  states its reason, as every panic in `src/` does. Registry functions stay
  total.
- **A slot cell is a node.** A combinator pays one for its function and a
  `hold` one for its initial value, constant though most of them are. It's what
  makes the parts addressable without names, so it's the price of the decision
  rather than overhead to trim.
- **Streams cost a node more in two places.** A cell's binding is four nodes
  besides its definition, and a stream's is five: Portia's `switch_stream`
  gives a stream with one consumer, so the switch has to be shared before
  several definitions can read it. And a `lift`, `map`, `snapshot` or `filter`
  is two nodes with its function's cell, however many cells it reads, where a
  `merge` is three. Portia's `merge` can't read a cell, so it only pairs the
  events that are simultaneous, and a second node applies the function. The
  node-count tests assert all of these.
- **A rebuild steps to an equal value.** A watch on a binding redefined with
  `(sample c)` prints its value again. A `calm` on every binding would hide it,
  at a node each. Not worth it until it bothers someone.
- **Editing a slot is redefinition.** There's no command that edits one part of
  a node. A slot edit is spelled as a redefinition of the whole binding, with
  `sample` for its state, until the REPL has a way to name a slot.
- **An initial value edited in place changes nothing until a reset.** When
  slots become editable, editing a running `hold`'s initial value changes what
  `default` returns, not the hold. That's Portia's semantics, and an editor
  will have to show the difference, or it will look broken.
- **Derived state has a name.** A `scan`'s state or a `once`'s flag isn't what
  it emits, so if they were forms, `sample` couldn't carry their state and a
  rebuild would lose it. Built from a `hold`, the state is a binding, and
  `sample` carries it like any other. The user writes two bindings for them
  instead of one.

**The order:**

1. Erased `Value`, `Cell<Fn>`, and explicit `lift` with lambdas, over today's
   cell-only types.
2. Streams: `input` as a stream, `hold`, `sample` and `default`, `map`,
   `snapshot`, `filter`, `merge`, and loops through a `hold`.
3. `defn`, with inferred parameters.

## Alternatives considered

**Keep the implicit lift as sugar.** `(def y (add x 1))` would still mean a
`lift`. It reads well for cells, and is ambiguous the moment `x` is a stream:
an implicit `map`, or an error. And it's a node per function, where an
explicit `lift` is one node for the whole body. Two ways to write one thing,
and the shorter one is slower.

**`lift` with a vector of cells.** `(lift [x] (add x 1))`, where each name in
the vector is a cell outside and its value inside. It's shorter, but it's
sugar for `(lift (fn [x] (add x 1)) x)`, and the sugar costs more than it
saves. `lift` would be the one combinator without a function slot. Passing a
literal or an expression would need a let-style vector to name it. And a
`defn` wouldn't fit: `(lift word x 3 "Fizz")` puts a name where the `fn` was,
which only works if there's a slot for it.

**Streams first, under the implicit lift.** It would ship streams sooner, but
it would mean deciding what `(add s 1)` means for a stream, and taking that
back once `map` is explicit. The split between the two languages is what
everything else stands on.

**`accumulate`, `scan`, `gate` and `once` as forms.** Each is shorter than what
builds it, and Portia has all four. But each is one more thing to check, to
document and to draw, for no graph the others can't describe, and `scan` and
`once` would hide state where `sample` can't reach it. If writing them out gets
tiresome, that's an argument for a `defgraph` that can hold state, not for more
forms.

**Lambdas as values.** A function you can pass, store in a binding, and return
puts function types in `Type`, and makes the type system higher-order. Nothing
needs that yet. A lambda in a combinator's slot, and `defn` for a named one,
covers every combinator.

**The initial value as a plain value, with no slot.** `(hold s 0)` would build
a hold from `0`, and `sample` would be the only way to bring a cell's value in.
It keeps "values are cells" from reaching a slot that's read once. But once the
hold is built, `0` is gone, and nothing can reset the hold to it without the
user remembering it. The slot is where the REPL keeps what a source file would.

**`(hold s c)` sampling `c` when it's built.** Then keeping state is
`(hold s c)`, and `sample` isn't needed. It reads as a hold that follows `c`,
which it doesn't, and it gives no way to tell "keep" from "follow". `sample`
says what it does.

**`default` as "the first value c ever had".** It's the same as the slot until
the slot is edited, or until c is redefined from a `sample`. After that, the
first value is a fact about history that nothing in the graph holds. The slot
is a cell.

**Typed nodes, with a Rust type per value type.** It keeps Portia's types
checking the graph, as `Node` does today. But a variadic `lift` whose arity and
argument types are known only when the line is checked would need a wiring
for every combination, and a function would need a Rust type per signature.
The checker types everything before the graph sees it, so the graph's own
typing adds friction and no safety.

**A switch on every slot.** Every input, function and initial value would be a
switch over a cell of its current source, so changing one part of a node
rewires it without rebuilding. It's what a graph without fan-out needs: if
edges are stored only on the consumer, replacing a node means finding its
consumers, and a switch on each consumer's edge avoids the search. The REPL
has the same indirection on the other side: a binding's one switch, shared by
every consumer, so a redefinition never has to find anyone. A switch per slot
would add a hold and a switch to every slot of every node, and buy only
rewiring without a rebuild. For a node whose state is its value, a rebuild
with `sample` gets the same values, as measured above. The two differ only
when an edit shares a transaction with an event, which edits never do. If they
ever must, this is the question to ask again, and moving to it changes how a
slot is built, not how the language reads.

**Recursion among `defn`s, through one table of functions.** Every lambda
would read one cell holding every function, so a call needs no edge per
callee, and recursion is just a lookup. But any `defn` redefined would
recompute every function in the program. Recursion isn't needed yet, and
refusing it keeps the function cells a graph with no cycles.

**Polymorphic `defn`s.** Inferring generic types for `(defn same [a b] (eq a b))`
would make it work on both `Int` and `Str`. Polymorphism should come as
explicit syntax with generic types, and that's a long way off. Until then an
ambiguous `defn` asks for an annotation.
