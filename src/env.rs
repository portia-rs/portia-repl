//! The namespace, held by the graph: every binding and every defgraph.
//!
//! [`Env`] is a cell, an `accumulate` over what the root construct made, so
//! collection traces through it and nothing it holds needs an anchor. The
//! REPL samples it, and never keeps a copy of its own.

use std::collections::HashMap;

use portia::{Input, Trace};

use crate::graph::Def;
use crate::read::Form;
use crate::ty::{InputToken, Node, Type};

/// Every binding and defgraph, in the order they were made.
#[derive(Clone, Default, Trace)]
pub struct Env {
    /// In definition order, for `graph`.
    bindings: Vec<Binding>,
    by_name: HashMap<String, usize>,
    /// In definition order, for `graph`.
    graphdefs: Vec<Graphdef>,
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

    /// `Env` with `change` made: the fold the graph's `accumulate` runs.
    pub(crate) fn with(&self, change: Change) -> Env {
        let mut env = self.clone();
        match change {
            Change::Bind(binding) => {
                env.by_name.insert(binding.name.clone(), env.bindings.len());
                env.bindings.push(binding);
            }
            Change::Describe { name, shown, uses } => {
                let i = env.by_name[&name];
                env.bindings[i].shown = shown;
                env.bindings[i].uses = uses;
            }
            Change::Graphdef(graph) => env.graphdefs.push(graph),
        }
        env
    }
}

/// A name with a fixed [`Type`] and a [`Node`].
#[derive(Clone, Trace)]
pub struct Binding {
    pub name: String,
    pub ty: Type,
    pub node: Node,
    pub kind: Kind,
    /// The definition as typed, for `graph`.
    pub shown: String,
    /// The bindings the definition names, for the cycle check.
    pub uses: Vec<String>,
}

/// How a binding changes once it's made.
#[derive(Clone, Copy, Trace)]
pub enum Kind {
    /// `set` sends to it.
    Input(InputToken),
    /// Its timer sends to it.
    Tick(Input<i64>),
    /// `def` redefines it.
    Defined(Input<Def>),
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
        let params: String = self.params.iter().map(|p| format!(" {p}")).collect();
        format!("({}{params})", self.name)
    }
}

/// What the root construct made of a command, for [`Env::with`].
pub(crate) enum Change {
    /// A new binding.
    Bind(Binding),
    /// A redefinition's new text and uses. Its new cell goes to the
    /// binding's own input, which only its construct reads, so the record
    /// comes separately.
    Describe {
        name: String,
        shown: String,
        uses: Vec<String>,
    },
    /// A new defgraph.
    Graphdef(Graphdef),
}
