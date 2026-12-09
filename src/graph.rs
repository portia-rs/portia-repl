//! The Portia side: the one running graph, and the `construct` that every
//! command which adds nodes goes through.
//!
//! Every command that adds nodes does so in a `construct` closure: the
//! build makes one input of [`Command`]s and a construct over it.
//! A command travels into the graph as an event, carrying what the
//! namespace records of it, the closure builds what it says, and an
//! `accumulate` folds the result into the [`Env`] cell. Nothing comes back
//! out: the REPL samples the `Env`.
//!
//! A defined binding is rebindable: its node is a `switch_cell` over a hold
//! of its current definition, a cell of cells. The hold is fed by a
//! construct of its own, over an input of [`Def`]s, so a redefinition is one
//! send to that input: the construct builds the new definition, the hold
//! takes it, and the switch moves to it at commit, in the one transaction.
//! Dependents name the switch, never the definition behind it.

use portia::{BuildContext, Builder, Cell, Input, Runtime, Source};

use crate::env::{Binding, Change, Env, Graphdef, Kind};
use crate::registry::Wire;
use crate::ty::{InputToken, Literal, Node};

/// What a `def` asks the graph to build: a tree whose leaves are bindings,
/// literals and parameters, and whose inner nodes are registry functions
/// and `defgraph` calls.
#[derive(Debug)]
pub enum Def {
    /// A registry function applied to arguments, each a definition of its
    /// own.
    Apply(Wire, Vec<Def>),
    /// A `defgraph` called with arguments: each is built once, and the
    /// body's [`Param`](Def::Param)s share it.
    Call(Vec<Def>, Box<Def>),
    /// An argument of the innermost call, by position.
    Param(usize),
    /// An existing binding.
    Binding(Node),
    /// A literal, to make a constant of.
    Literal(Literal),
}

impl Def {
    /// Builds the definition's cell: a cell for each application and each
    /// literal in it, and none for a binding it names. The cells under the
    /// top one are plain, with no binding's switch: nothing names them, so
    /// nothing redefines them.
    pub fn build(self, b: &mut BuildContext) -> Node {
        self.build_with(b, &[])
    }

    /// [`build`](Def::build), inside a call whose arguments are `params`.
    fn build_with(self, b: &mut BuildContext, params: &[Node]) -> Node {
        match self {
            Def::Apply(wire, args) => {
                let args = build_all(b, args, params);
                wire(b, &args)
            }
            Def::Call(args, body) => {
                let args = build_all(b, args, params);
                body.build_with(b, &args)
            }
            Def::Param(i) => params[i],
            Def::Binding(node) => node,
            Def::Literal(literal) => literal.constant(b),
        }
    }
}

fn build_all(b: &mut BuildContext, defs: Vec<Def>, params: &[Node]) -> Vec<Node> {
    defs.into_iter()
        .map(|def| def.build_with(b, params))
        .collect()
}

/// An event of the root construct, with what [`Env`] records of it.
#[derive(Debug)]
pub enum Command {
    /// An input cell starting at the literal.
    Input {
        name: String,
        literal: Literal,
        shown: String,
    },
    /// An `Int` input starting at 0, whose timer the REPL starts.
    Tick { name: String, shown: String },
    /// A defined binding.
    Define {
        name: String,
        def: Def,
        shown: String,
        uses: Vec<String>,
    },
    /// A redefinition's new text and uses, once its definition has gone to
    /// the binding's own input.
    Describe {
        name: String,
        shown: String,
        uses: Vec<String>,
    },
    /// A defgraph, which builds nothing.
    Defgraph(Graphdef),
}

/// The running graph.
pub struct Graph {
    runtime: Runtime,
    commands: Input<Command>,
    env: Cell<Env>,
}

impl Graph {
    /// Builds the graph: an input of commands, the construct over it, and
    /// the [`Env`] it folds into.
    pub fn new() -> Graph {
        let mut runtime = Runtime::local();
        let (commands, env) = runtime.build(|b| {
            let (commands, commands_in) = b.input::<Command>();
            let env =
                commands
                    .construct(b, make)
                    .accumulate(b, Env::default(), |change, env: &Env| env.with(change));
            (commands_in, env)
        });
        Graph {
            runtime,
            commands,
            env,
        }
    }

    /// Runs one command as a transaction of its own.
    pub fn send(&mut self, command: Command) {
        self.runtime.send(self.commands, command);
    }

    /// Redefines a binding: one send, so one transaction.
    pub fn redefine(&mut self, binding: Input<Def>, def: Def) {
        self.runtime.send(binding, def);
    }

    /// The namespace, as of the last transaction.
    pub fn env(&self) -> &Env {
        self.runtime.sample(self.env)
    }

    /// The runtime, for sends and listeners.
    pub fn runtime(&mut self) -> &mut Runtime {
        &mut self.runtime
    }
}

impl Default for Graph {
    fn default() -> Graph {
        Graph::new()
    }
}

/// The root construct's closure.
fn make(b: &mut BuildContext, command: Command) -> Change {
    let binding = |name, node: Node, kind, shown, uses| Binding {
        name,
        ty: node.ty(),
        node,
        kind,
        shown,
        uses,
    };
    match command {
        Command::Input {
            name,
            literal,
            shown,
        } => {
            let (node, input) = literal.input(b);
            Change::Bind(binding(name, node, Kind::Input(input), shown, Vec::new()))
        }
        Command::Tick { name, shown } => {
            let (node, input) = Literal::Int(0).input(b);
            let InputToken::Int(input) = input else {
                unreachable!("portia-repl: an Int literal makes an Int input")
            };
            Change::Bind(binding(name, node, Kind::Tick(input), shown, Vec::new()))
        }
        Command::Define {
            name,
            def,
            shown,
            uses,
        } => {
            let first = def.build(b);
            let (node, redefine) = bind_node(b, first);
            Change::Bind(binding(name, node, Kind::Defined(redefine), shown, uses))
        }
        Command::Describe { name, shown, uses } => Change::Describe { name, shown, uses },
        Command::Defgraph(graph) => Change::Graphdef(graph),
    }
}

/// A rebindable binding over its first definition: [`bind`] for the cell
/// type of the definition's arm.
fn bind_node(b: &mut BuildContext, first: Node) -> (Node, Input<Def>) {
    match first {
        Node::IntCell(cell) => {
            let (cell, redefine) = bind(b, cell, Node::int);
            (Node::IntCell(cell), redefine)
        }
        Node::BoolCell(cell) => {
            let (cell, redefine) = bind(b, cell, Node::bool);
            (Node::BoolCell(cell), redefine)
        }
        Node::StrCell(cell) => {
            let (cell, redefine) = bind(b, cell, Node::str);
            (Node::StrCell(cell), redefine)
        }
    }
}

/// The cell of cells under a binding: an input of definitions, a construct
/// that builds each, a hold of the current one, and the switch dependents
/// name. Four nodes, besides the definition's own. `cell` recovers the
/// concrete cell from a definition's [`Node`]: the hold is typed, so every
/// definition the construct builds must be of the binding's type.
fn bind<A: 'static>(
    b: &mut BuildContext,
    first: Cell<A>,
    cell: fn(Node) -> Cell<A>,
) -> (Cell<A>, Input<Def>) {
    let (redefinitions, redefine) = b.input::<Def>();
    let definitions = redefinitions.construct(b, move |b, def| cell(def.build(b)));
    let current = definitions.hold(b, first);
    (current.switch_cell(b), redefine)
}
