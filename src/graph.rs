//! The Portia side: the one running graph, and the `construct` that every
//! command which adds nodes goes through.
//!
//! The build makes one input of [`Command`]s, shared, a [`Router`] over it,
//! and a construct over it. A command travels into the graph as an event,
//! carrying what the namespace records of it, the closure builds what it
//! says, and an `accumulate_mut` folds the result into the [`Env`] state,
//! in place. Nothing comes back out: the REPL samples the `Env`.
//!
//! Each binding that changes after it's made selects its own key from the
//! router: an input's selects its sets, and a defined binding's its
//! redefinitions. Its node is a `switch_cell` over a hold of its current
//! definition, a cell of cells. The hold is fed by a construct over its
//! select, so a redefinition is one command: the construct builds the new
//! definition, the hold takes it, and the switch moves to it at commit,
//! in the transaction that also records it in `Env`. Dependents name the
//! switch, never the definition behind it.

use std::rc::Rc;

use portia::{BuildContext, Builder, Cell, Input, Runtime, Source, State, Stream};

use crate::env::{Binding, Change, Env, Graphdef, Kind};
use crate::registry::Wire;
use crate::route::{Key, Router};
use crate::ty::{Literal, Node};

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
    /// nothing redefines them. It borrows the definition, which a command
    /// holds behind an `Rc`.
    pub fn build(&self, b: &mut BuildContext) -> Node {
        self.build_with(b, &[])
    }

    /// [`build`](Def::build), inside a call whose arguments are `params`.
    fn build_with(&self, b: &mut BuildContext, params: &[Node]) -> Node {
        match self {
            Def::Apply(wire, args) => {
                let args = build_all(b, args, params);
                wire(b, &args)
            }
            Def::Call(args, body) => {
                let args = build_all(b, args, params);
                body.build_with(b, &args)
            }
            Def::Param(i) => params[*i],
            Def::Binding(node) => *node,
            Def::Literal(literal) => literal.clone().constant(b),
        }
    }
}

fn build_all(b: &mut BuildContext, defs: &[Def], params: &[Node]) -> Vec<Node> {
    defs.iter().map(|def| def.build_with(b, params)).collect()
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
    /// A value for the input whose key this is.
    Set { key: Key, literal: Literal },
    /// A new definition for the defined binding whose key this is.
    Redefine {
        name: String,
        key: Key,
        def: Def,
        shown: String,
        uses: Vec<String>,
    },
    /// A defgraph, which builds nothing.
    Defgraph(Graphdef),
}

impl Command {
    /// The key of the binding this command is for, if it's for one that
    /// exists.
    fn key(&self) -> Option<Key> {
        match self {
            Command::Set { key, .. } | Command::Redefine { key, .. } => Some(*key),
            _ => None,
        }
    }
}

/// The running graph.
pub struct Graph {
    runtime: Runtime,
    commands: Input<Rc<Command>>,
    env: State<Env>,
}

impl Graph {
    /// Builds the graph: an input of commands, the router and construct
    /// over it, and the [`Env`] it folds into.
    pub fn new() -> Graph {
        let mut runtime = Runtime::local();
        let (commands, env) = runtime.build(|b| {
            let (commands, commands_in) = b.input::<Rc<Command>>();
            let commands = commands.share(b);
            let router = Router::new(commands, Command::key);
            let env = commands
                .construct(b, move |b, command| make(b, &router, &command))
                .filter_map(|change| change)
                .accumulate_mut(b, Env::default(), |change, env: &mut Env| env.apply(change));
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
        self.runtime.send(self.commands, Rc::new(command));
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

/// The root construct's closure: what a command makes, and what `Env`
/// records of it. A set makes nothing here; its input's select takes it.
fn make(b: &mut BuildContext, router: &Router<Command>, command: &Command) -> Option<Change> {
    let binding = |name: &String, node: Node, kind, shown: &String, uses: Vec<String>| Binding {
        name: name.clone(),
        ty: node.ty(),
        node,
        kind,
        shown: shown.clone(),
        uses,
    };
    let change = match command {
        Command::Input {
            name,
            literal,
            shown,
        } => {
            let (key, sets) = router.select_fresh(b);
            let values = sets.filter_map(|command| match &*command {
                Command::Set { literal, .. } => Some(literal.clone()),
                _ => None,
            });
            let node = literal.clone().hold(b, values);
            Change::Bind(binding(name, node, Kind::Input(key), shown, Vec::new()))
        }
        Command::Tick { name, shown } => {
            let (cell, input) = b.input_cell(0i64);
            let node = Node::IntCell(cell);
            Change::Bind(binding(name, node, Kind::Tick(input), shown, Vec::new()))
        }
        Command::Define {
            name,
            def,
            shown,
            uses,
        } => {
            let first = def.build(b);
            let (key, redefinitions) = router.select_fresh(b);
            let node = bind_node(b, first, redefinitions);
            Change::Bind(binding(name, node, Kind::Defined(key), shown, uses.clone()))
        }
        Command::Set { .. } => return None,
        Command::Redefine {
            name, shown, uses, ..
        } => Change::Describe {
            name: name.clone(),
            shown: shown.clone(),
            uses: uses.clone(),
        },
        Command::Defgraph(graph) => Change::Graphdef(graph.clone()),
    };
    Some(change)
}

/// A rebindable binding over its first definition: [`bind`] for the cell
/// type of the definition's arm.
fn bind_node(b: &mut BuildContext, first: Node, redefinitions: Stream<Rc<Command>>) -> Node {
    match first {
        Node::IntCell(cell) => Node::IntCell(bind(b, cell, redefinitions, Node::int)),
        Node::BoolCell(cell) => Node::BoolCell(bind(b, cell, redefinitions, Node::bool)),
        Node::StrCell(cell) => Node::StrCell(bind(b, cell, redefinitions, Node::str)),
    }
}

/// The cell of cells under a binding: its select of redefinitions, a
/// construct that builds each, a hold of the current one, and the switch
/// dependents name. Four nodes, besides the definition's own. `cell`
/// recovers the concrete cell from a definition's [`Node`]: the hold is
/// typed, so every definition the construct builds must be of the
/// binding's type.
fn bind<A: 'static>(
    b: &mut BuildContext,
    first: Cell<A>,
    redefinitions: Stream<Rc<Command>>,
    cell: fn(Node) -> Cell<A>,
) -> Cell<A> {
    let definitions = redefinitions.construct(b, move |b, command| {
        let Command::Redefine { def, .. } = &*command else {
            unreachable!("portia-repl: the checks sent {command:?} to a defined binding")
        };
        cell(def.build(b))
    });
    definitions.hold(b, first).switch_cell(b)
}
