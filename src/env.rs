//! The namespace, held by the graph: every binding, every defgraph and every
//! defn, and which bindings are watched.
//!
//! [`Env`] is a state, an `accumulate_mut` over what the root construct
//! made, so collection traces through it and nothing it holds needs an
//! anchor. Only the graph reads it: the REPL keeps no copy of its own.

use std::collections::HashMap;

use portia::{Cell, Input, Trace};

use crate::func::Func;
use crate::read::Form;
use crate::route::Key;
use crate::ty::{Node, NodeType, Type, Value};

/// Every binding, defgraph and defn, each in the order they were made, and
/// the names being watched.
#[derive(Clone, Default, Trace)]
pub struct Env {
    /// In definition order, for `graph`.
    bindings: Vec<Binding>,
    by_name: HashMap<String, usize>,
    /// In definition order, for `graph`.
    graphdefs: Vec<Graphdef>,
    /// In definition order, for `graph`.
    defns: Vec<Defn>,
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

    /// The defn called `name`.
    pub fn defn(&self, name: &str) -> Option<&Defn> {
        self.defns.iter().find(|defn| defn.name == name)
    }

    /// Every defn, in definition order.
    pub fn defns(&self) -> &[Defn] {
        &self.defns
    }

    /// What calls the defn called `name`, if anything does: a defn, a
    /// binding, or a defgraph, whose calls are in whatever it builds.
    pub fn caller(&self, name: &str) -> Option<&str> {
        let calls = |calls: &[String]| calls.iter().any(|call| call == name);
        let defns = self.defns.iter().map(|defn| (&defn.name, &defn.uses));
        let bindings = self
            .bindings
            .iter()
            .map(|binding| (&binding.name, &binding.calls));
        let graphdefs = self
            .graphdefs
            .iter()
            .map(|graph| (&graph.name, &graph.calls));
        defns
            .chain(bindings)
            .chain(graphdefs)
            .find(|(_, called)| calls(called))
            .map(|(name, _)| name.as_str())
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
                calls,
            } => {
                let binding = &mut self.bindings[self.by_name[&name]];
                binding.initial = initial;
                binding.shown = shown;
                binding.uses = uses;
                binding.calls = calls;
            }
            Change::Graphdef(graph) => self.graphdefs.push(graph),
            Change::Defn(defn) => self.defns.push(defn),
            Change::Redefn(new) => {
                if let Some(defn) = self.defns.iter_mut().find(|defn| defn.name == new.name) {
                    defn.params = new.params;
                    defn.types = new.types;
                    defn.result = new.result;
                    defn.shown = new.shown;
                    defn.uses = new.uses;
                }
            }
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
    /// The defns the definition calls, wherever in it they are.
    pub calls: Vec<String>,
}

/// How a binding changes once it's made.
#[derive(Clone, Copy, Trace)]
pub enum Kind {
    /// `send` sends to it, routed by its key.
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
    /// The defns the body calls.
    pub calls: Vec<String>,
    /// The `defgraph` as typed, for `graph`.
    pub shown: String,
}

impl Graphdef {
    /// A call with its parameters for arguments, as `(g a b)`.
    pub fn usage(&self) -> String {
        usage(&self.name, &self.params)
    }
}

/// A `defn`: a named function of values, which any `fn` or later `defn` can
/// call.
#[derive(Clone, Debug, Trace)]
pub struct Defn {
    pub name: String,
    pub params: Vec<String>,
    /// The parameters' types, in order.
    pub types: Vec<Type>,
    pub result: Type,
    /// The function, with its own callees linked: a switch, as a binding's
    /// node is. A caller's function reads it from here.
    pub func: Cell<Func>,
    /// `defn` redefines it, routed by its key.
    pub key: Key,
    /// The definition as typed, without the name, for `graph` and `help`.
    pub shown: String,
    /// The defns the body calls, for the check that it can't reach itself.
    pub uses: Vec<String>,
}

impl Defn {
    /// A call with its parameters for arguments, as `(f a b)`.
    pub fn usage(&self) -> String {
        usage(&self.name, &self.params)
    }
}

fn usage(name: &str, params: &[String]) -> String {
    let mut call = vec![name];
    call.extend(params.iter().map(String::as_str));
    format!("({})", call.join(" "))
}

/// What a redefinition changes of the [`Defn`] called `name`, besides its
/// function.
#[derive(Clone, Debug)]
pub struct Redefn {
    pub name: String,
    pub params: Vec<String>,
    pub types: Vec<Type>,
    pub result: Type,
    pub shown: String,
    pub uses: Vec<String>,
}

/// What the root construct made of a command, for [`Env::apply`].
pub(crate) enum Change {
    /// A new binding.
    Bind(Binding),
    /// A redefinition's new text, names and initial-value slot. Its new node
    /// is built by the binding's own construct, in the same transaction.
    Describe {
        name: String,
        initial: Option<Cell<Value>>,
        shown: String,
        uses: Vec<String>,
        calls: Vec<String>,
    },
    /// A new defgraph.
    Graphdef(Graphdef),
    /// A new defn.
    Defn(Defn),
    /// A redefined defn. Its new function is built by its own construct, in the
    /// same transaction.
    Redefn(Redefn),
    /// A binding now watched.
    Watch(String),
    /// A binding no longer watched.
    Unwatch(String),
}
