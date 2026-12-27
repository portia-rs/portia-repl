//! A typed binding REPL over one running Portia graph: the first steps
//! towards a live-editable programming image in the tradition of Lisp and
//! Smalltalk, built on FRP with Sodium's semantics as Portia implements
//! them.
//!
//! It began as a probe of whether `construct`, Portia's counterpart of
//! Sodium's `execute`, could carry live rewiring of a running, strongly
//! typed graph. The harness that answered is tagged `findings-harness`;
//! since then the REPL's state has moved into the graph.
//!
//! The commands, one parenthesized form per line, `;` starting a comment:
//!
//! | Command | Meaning |
//! |---|---|
//! | `(input s Int)` | Declare an input stream of `Int`, `Bool` or `Str`. |
//! | `(def y (lift (fn [a] (add a (mul a 2))) x))` | Bind `y` to a lift: a function of values, over cells. Its cells can be bindings, literals, lifts and defgraph calls. |
//! | `(def t (map (fn [e] (mul e 2)) s))` | Bind `t` to a function of each event of `s`. |
//! | `(def t (snapshot (fn [e a] (add e a)) s x))` | The same, with the value of the cell `x` as well. |
//! | `(def t (filter (fn [e] (gt e 0)) s))` | Bind `t` to the events of `s` its function keeps. It can read cells, as a snapshot does. |
//! | `(def u (merge (fn [a b] (add a b)) s t))` | Bind `u` to the events of both, with its function where both fire. |
//! | `(def c (hold s 0))` | Bind `c` to a cell of the latest event of `s`, starting at `0`. |
//! | `(def n (hold (snapshot (fn [e n] (add e n)) s n) 0))` | Bind `n` to the sum of the events of `s`: a hold can read itself, through a snapshot or a filter. |
//! | `(def c (hold t (sample c)))` | Redefine a hold and keep its value; `(default c)` resets it to where it started. |
//! | `(def y x)` | Bind `y` to an existing binding, or to a literal. |
//! | `(def y (lift (fn [a] (mul a a)) x))` | Redefine `y`, of the same type and with no cycle; everything downstream follows. |
//! | `(defgraph g [a n] (lift (fn [a n] (add (mul a n) 1)) a n))` | Name a body of graph building: `(def y (g x 2))` builds it afresh, with `x` and `2` for `a` and `n`. |
//! | `(defn f [a n] (add (mul a n) 1))` | Name a function of values, which any `fn` or other `defn` can call. A parameter whose type the body doesn't decide is written `(a Int)`. Redefining it reaches every caller, and keeps its type while it has one. |
//! | `(def y (lift f x 2))` | A `defn` or a built-in function can go by name where a `fn` does. |
//! | `(send s 5)` | Send an event to an input stream. |
//! | `(watch y)` | Print `y = value` now and at every step of a cell, or at every event of a stream. |
//! | `(unwatch y)` | Stop printing `y`. |
//! | `(graph)` | Print every binding with its type and definition. |
//! | `(tick t 1000)` | An `Int` stream a timer thread sends 1, 2, 3, ... to, one every 1000 ms. |
//! | `(help)` | List the help topics: `(help commands)`, `(help fns)`, `(help all)` and `(help name)`. |

mod check;
pub mod clock;
mod env;
pub mod func;
mod graph;
mod infer;
mod interpret;
pub mod read;
pub mod registry;
mod repl;
mod route;
pub mod ty;

pub use repl::Repl;
