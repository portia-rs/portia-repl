//! The namespace, held by the graph: every binding and every defgraph, and
//! which bindings are watched.
//!
//! [`Env`] is a state, an `accumulate_mut` over what the root construct
//! made, so collection traces through it and nothing it holds needs an
//! anchor. Only the graph reads it: the REPL keeps no copy of its own.

use std::collections::HashMap;

use portia::{Cell, Input, Trace};

use crate::read::Form;
use crate::route::Key;
use crate::ty::{Node, NodeType, Value};

/// Every binding and defgraph, in the order they were made, and the names
/// being watched.
#[derive(Clone, Default, Trace)]
pub struct Env {
    /// In definition order, for `graph`.
    bindings: Vec<Binding>,
    by_name: HashMap<String, usize>,
    /// In definition order, for `graph`.
    graphdefs: Vec<Graphdef>,
    /// The watched bindings. The REPL holds their listeners.
    watching: Vec<String>,
}

impl Env {
    /// The binding called `name`.
    pub fn binding(&self, name: &str) -> Option<&Binding> {
        self.by_name.get(name).map(|&i| &self.bindings[i])
    }

    /// Every binding, in definition order.
    pub fn bindings(&self) -> &[Binding] {
        &self.bindings
    }

    /// The defgraph called `name`.
    pub fn graphdef(&self, name: &str) -> Option<&Graphdef> {
        self.graphdefs.iter().find(|graph| graph.name == name)
    }

    /// Every defgraph, in definition order.
    pub fn graphdefs(&self) -> &[Graphdef] {
        &self.graphdefs
    }

    /// Whether the binding called `name` is watched.
    pub fn watched(&self, name: &str) -> bool {
        self.watching.iter().any(|watched| watched == name)
    }

    /// Makes `change`, in place: the fold the graph's `accumulate_mut` runs.
    pub(crate) fn apply(&mut self, change: Change) {
        match change {
            Change::Bind(binding) => {
                self.by_name
                    .insert(binding.name.clone(), self.bindings.len());
                self.bindings.push(binding);
            }
            Change::Describe {
                name,
                initial,
                shown,
                uses,
            } => {
                let binding = &mut self.bindings[self.by_name[&name]];
                binding.initial = initial;
                binding.shown = shown;
                binding.uses = uses;
            }
            Change::Graphdef(graph) => self.graphdefs.push(graph),
            Change::Watch(name) => self.watching.push(name),
            Change::Unwatch(name) => self.watching.retain(|watched| *watched != name),
        }
    }
}

/// A name with a fixed [`NodeType`] and a [`Node`].
#[derive(Clone, Trace)]
pub struct Binding {
    pub name: String,
    pub ty: NodeType,
    pub node: Node,
    pub kind: Kind,
    /// The initial-value slot of the binding's current definition, if that's
    /// a `hold`. A hold reads its initial value once, when it's built, so
    /// this is what keeps it.
    pub initial: Option<Cell<Value>>,
    /// The definition as typed, for `graph`.
    pub shown: String,
    /// The bindings the definition depends on, for the cycle check.
    pub uses: Vec<String>,
}

/// How a binding changes once it's made.
#[derive(Clone, Copy, Trace)]
pub enum Kind {
    /// `set` sends to it if it's a cell, and `send` if it's a stream,
    /// routed by its key.
    Input(Key),
    /// Its timer sends to it.
    Tick(Input<i64>),
    /// `def` redefines it, routed by its key.
    Defined(Key),
}

/// A `defgraph`: a body that names only its parameters, checked and
/// spliced in afresh at each call.
#[derive(Clone, Debug, Trace)]
pub struct Graphdef {
    pub name: String,
    pub params: Vec<String>,
    pub body: Form,
    /// The `defgraph` as typed, for `graph`.
    pub shown: String,
}

impl Graphdef {
    /// A call with its parameters for arguments, as `(g a b)`.
    pub fn usage(&self) -> String {
        let mut call = vec![self.name.as_str()];
        call.extend(self.params.iter().map(String::as_str));
        format!("({})", call.join(" "))
    }
}

/// What the root construct made of a command, for [`Env::apply`].
pub(crate) enum Change {
    /// A new binding.
    Bind(Binding),
    /// A redefinition's new text, uses and initial-value slot. Its new node
    /// is built by the binding's own construct, in the same transaction.
    Describe {
        name: String,
        initial: Option<Cell<Value>>,
        shown: String,
        uses: Vec<String>,
    },
    /// A new defgraph.
    Graphdef(Graphdef),
    /// A binding now watched.
    Watch(String),
    /// A binding no longer watched.
    Unwatch(String),
}
