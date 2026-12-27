//! The Portia side: the one running graph, which reads and checks each
//! line, and the `construct` that every command which adds nodes goes
//! through.
//!
//! The build makes one input of lines. Each is read and checked in a
//! snapshot of the [`Env`] state, which parts it into a [`Command`] for the
//! graph or an [`Effect`] for the REPL. The commands are shared, with a
//! [`Router`] and a construct over them. A command carries what the
//! namespace records of it, the closure builds what it says, and an
//! `accumulate_mut` folds the result into `Env`, in place, closed as a loop
//! back into the snapshot. A tick's construct also emits the timer to start,
//! with the input it built, and those join the snapshot's effects on one
//! stream, which a listener buffers for the REPL.
//!
//! Each binding that changes after it's made selects its own key from the
//! router: an input's selects its events, and a defined binding's its
//! redefinitions. A defined binding's node is a switch over a hold of its
//! current definition: a `switch_cell` over a cell of cells, or a shared
//! `switch_stream` over a cell of streams. The hold is fed by a construct
//! over its select, so a redefinition is one command: the construct builds
//! the new definition, the hold takes it, and the switch moves to it at
//! commit, in the transaction that also records it in `Env`. Dependents
//! name the switch, never the definition behind it.

use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

use portia::{BuildContext, Builder, Cell, Input, Lift, Runtime, Shared, Source, Stream};

use crate::env::{Binding, Change, Env, Graphdef, Kind};
use crate::func::Func;
use crate::interpret::{line, split};
use crate::route::{Key, Router};
use crate::ty::{Node, NodeType, Type, Value};

/// What a `def` asks the graph to build: a tree whose leaves are bindings,
/// literals and parameters, and whose inner nodes are lifts, snapshots and
/// `defgraph` calls. A hold can only be the root.
#[derive(Debug)]
pub enum Def {
    /// A function lifted over cells, each a definition of its own.
    Lift(Func, Vec<Def>),
    /// A function of each of a stream's events and the values of cells: a
    /// `snapshot`, or a `map` if there are none.
    Snapshot(Func, Box<Def>, Vec<Def>),
    /// A stream held in a cell.
    Hold(Box<Def>, Initial),
    /// A `defgraph` called with arguments: each is built once, and the
    /// body's [`Param`](Def::Param)s share it.
    Call(Vec<Def>, Box<Def>),
    /// An argument of the innermost call, by position.
    Param(usize),
    /// An existing binding.
    Binding(Node),
    /// A literal, to make a constant of.
    Literal(Value),
}

/// Where a hold starts.
#[derive(Debug)]
pub enum Initial {
    /// At a literal.
    Literal(Value),
    /// At the value a cell has when the hold is built: a binding's, for a
    /// `sample`, or a binding's initial-value slot, for a `default`. It's
    /// read once, and the hold doesn't follow it.
    Sample(Cell<Value>),
}

impl Initial {
    /// The value. A sample is the cell's from the start of the transaction,
    /// so a hold and its slot, which each ask, get the same one.
    fn value(&self, b: &BuildContext) -> Value {
        match self {
            Initial::Literal(value) => value.clone(),
            Initial::Sample(cell) => cell.sample(b).clone(),
        }
    }
}

impl Def {
    /// Builds the definition's node: one for each lift or snapshot, its
    /// function and each literal in it, and none for a binding it names. The
    /// nodes under the top one are plain, with no binding's switch: nothing names them, so
    /// nothing redefines them. It borrows the definition, which a command
    /// holds behind an `Rc`.
    pub fn build(&self, b: &mut BuildContext) -> Node {
        self.build_with(b, &[])
    }

    /// The definition's initial-value slot, if it's a hold: a cell that keeps
    /// the value the hold started at. The root construct makes it, apart from
    /// the hold, because it's what tells [`Env`], and a redefinition's hold
    /// is built in the binding's own construct.
    fn slot(&self, b: &mut BuildContext) -> Option<Cell<Value>> {
        match self {
            Def::Hold(_, initial) => {
                let value = initial.value(b);
                Some(b.constant(value))
            }
            _ => None,
        }
    }

    /// [`build`](Def::build), inside a call whose arguments are `params`.
    fn build_with(&self, b: &mut BuildContext, params: &[Node]) -> Node {
        match self {
            Def::Lift(func, args) => {
                let func = b.constant(func.clone());
                let args = build_all(b, args, params);
                let args: Vec<_> = args.into_iter().map(Node::cell).collect();
                Node::Cell(lift(b, func, &args))
            }
            Def::Snapshot(func, stream, cells) => {
                let func = b.constant(func.clone());
                let stream = stream.build_with(b, params).stream();
                let cells = build_all(b, cells, params);
                let cells: Vec<_> = cells.into_iter().map(Node::cell).collect();
                Node::Stream(snapshot(b, func, stream, &cells))
            }
            Def::Hold(stream, initial) => {
                let stream = stream.build_with(b, params).stream();
                let initial = initial.value(b);
                Node::Cell(stream.hold(b, initial))
            }
            Def::Call(args, body) => {
                let args = build_all(b, args, params);
                body.build_with(b, &args)
            }
            Def::Param(i) => params[*i],
            Def::Binding(node) => *node,
            Def::Literal(value) => Node::Cell(b.constant(value.clone())),
        }
    }
}

fn build_all(b: &mut BuildContext, defs: &[Def], params: &[Node]) -> Vec<Node> {
    defs.iter().map(|def| def.build_with(b, params)).collect()
}

/// The function in `func` over the cells of its arguments: one node, which
/// reads the function and the arguments, so either stepping steps it.
fn lift(b: &mut BuildContext, func: Cell<Func>, args: &[Cell<Value>]) -> Cell<Value> {
    match *args {
        [v1] => (func, v1).lift(b, |f, v1| f.call(core::slice::from_ref(v1))),
        [v1, v2] => (func, v1, v2).lift(b, |f, v1, v2| f.call(&[v1.clone(), v2.clone()])),
        [v1, v2, v3] => (func, v1, v2, v3).lift(b, |f, v1, v2, v3| {
            f.call(&[v1.clone(), v2.clone(), v3.clone()])
        }),
        [v1, v2, v3, v4] => (func, v1, v2, v3, v4).lift(b, |f, v1, v2, v3, v4| {
            f.call(&[v1.clone(), v2.clone(), v3.clone(), v4.clone()])
        }),
        [v1, v2, v3, v4, v5] => (func, v1, v2, v3, v4, v5).lift(b, |f, v1, v2, v3, v4, v5| {
            f.call(&[v1.clone(), v2.clone(), v3.clone(), v4.clone(), v5.clone()])
        }),
        #[expect(
            clippy::unreachable,
            reason = "the checks give a lift one to five cells, as many as Portia's tuple lift takes besides the function"
        )]
        _ => unreachable!("portia-repl: a lift over {} cells", args.len()),
    }
}

/// The function in `func` over each event and the values the cells had at
/// the start of its transaction: one node, which only the stream fires.
/// Portia's `snapshot` reads one cell and is no node of its own, so this
/// chains one for each cell, gathering the values, and a last for the
/// function.
fn snapshot(
    b: &mut BuildContext,
    func: Cell<Func>,
    stream: Shared<Value>,
    cells: &[Cell<Value>],
) -> Shared<Value> {
    fn gather(mut args: Vec<Value>, value: &Value) -> Vec<Value> {
        args.push(value.clone());
        args
    }
    let call = |args: Vec<Value>, func: &Func| func.call(&args);
    let args = stream.map(|event| vec![event]);
    match *cells {
        [] => args.snapshot(func, call).share(b),
        [c1] => args.snapshot(c1, gather).snapshot(func, call).share(b),
        [c1, c2] => args
            .snapshot(c1, gather)
            .snapshot(c2, gather)
            .snapshot(func, call)
            .share(b),
        [c1, c2, c3] => args
            .snapshot(c1, gather)
            .snapshot(c2, gather)
            .snapshot(c3, gather)
            .snapshot(func, call)
            .share(b),
        [c1, c2, c3, c4] => args
            .snapshot(c1, gather)
            .snapshot(c2, gather)
            .snapshot(c3, gather)
            .snapshot(c4, gather)
            .snapshot(func, call)
            .share(b),
        [c1, c2, c3, c4, c5] => args
            .snapshot(c1, gather)
            .snapshot(c2, gather)
            .snapshot(c3, gather)
            .snapshot(c4, gather)
            .snapshot(c5, gather)
            .snapshot(func, call)
            .share(b),
        #[expect(
            clippy::unreachable,
            reason = "the checks give a snapshot at most five cells, and a map none"
        )]
        _ => unreachable!("portia-repl: a snapshot of {} cells", cells.len()),
    }
}

/// An event of the root construct, with what [`Env`] records of it.
#[derive(Debug)]
pub enum Command {
    /// An input stream of the type.
    Input {
        name: String,
        ty: Type,
        shown: String,
    },
    /// An `Int` stream, whose timer the REPL starts.
    Tick {
        name: String,
        shown: String,
        period: Duration,
    },
    /// A defined binding.
    Define {
        name: String,
        ty: NodeType,
        def: Def,
        shown: String,
        uses: Vec<String>,
    },
    /// An event for the input whose key this is.
    Send { key: Key, literal: Value },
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
    /// A watch on a binding's node, whose listener the REPL adds.
    Watch { name: String, node: Node },
    /// The end of a watch, whose listener the REPL removes.
    Unwatch(String),
}

impl Command {
    /// The key of the binding this command is for, if it's for one that
    /// exists.
    fn key(&self) -> Option<Key> {
        match self {
            Command::Send { key, .. } | Command::Redefine { key, .. } => Some(*key),
            _ => None,
        }
    }
}

/// What a line asks of the world outside the graph, which the REPL does
/// after the line's transaction.
#[derive(Debug)]
pub enum Effect {
    /// Lines to print.
    Say(Vec<String>),
    /// Why the line was refused. Nothing was built.
    Error(String),
    /// A timer for a tick's input, which the graph has built.
    StartTimer { period: Duration, input: Input<i64> },
    /// A listener to add on a binding's node, printing as `name`.
    Watch { name: String, node: Node },
    /// The listener on `name` to remove.
    Unwatch(String),
}

/// The running graph: lines in, effects out.
pub struct Graph {
    runtime: Runtime,
    lines: Input<String>,
    effects: Rc<RefCell<Vec<Effect>>>,
}

impl Graph {
    /// Builds the graph: an input of lines, the read and check in a snapshot
    /// of [`Env`], the router and construct over the commands it passes, and
    /// the `Env` they fold into, closed as a loop back into the snapshot.
    pub fn new() -> Graph {
        let mut runtime = Runtime::local();
        let (lines, effects) = runtime.build(|b| {
            let (lines, lines_in) = b.input::<String>();
            let (env, env_loop) = b.state_loop::<Env>();
            let (commands, effects) = lines
                .snapshot(env, |text: String, env: &Env| split(line(env, &text)))
                .unzip(b);
            let commands = commands.filter_map(|command| command).share(b);
            let router = Router::new(commands, Command::key);
            let (changes, timers) = commands
                .construct(b, move |b, command| make(b, &router, &command))
                .unzip(b);
            let next = changes.filter_map(|change| change).accumulate_mut(
                b,
                Env::default(),
                |change, env: &mut Env| env.apply(change),
            );
            env_loop.close(b, next);
            // A line gives a command or an effect, never both, so the
            // two never fire in one instant and the bias decides nothing.
            let effects = effects
                .filter_map(|effect| effect)
                .or_else(b, timers.filter_map(|effect| effect))
                .node(b);
            (lines_in, effects)
        });
        let buffer: Rc<RefCell<Vec<Effect>>> = Rc::default();
        let into = buffer.clone();
        runtime
            .listen(effects, move |effect| into.borrow_mut().push(effect))
            .keep();
        Graph {
            runtime,
            lines,
            effects: buffer,
        }
    }

    /// Runs one line as a transaction of its own, and returns what it asks
    /// the REPL to do.
    pub fn send(&mut self, line: String) -> Vec<Effect> {
        self.runtime.send(self.lines, line);
        self.effects.take()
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

/// The root construct's closure: what a command makes, what `Env` records
/// of it, and what it asks the REPL to do: start a tick's timer, or add or
/// remove a watch's listener. A send makes nothing here; its input's select
/// takes it.
fn make(
    b: &mut BuildContext,
    router: &Router<Command>,
    command: &Command,
) -> (Option<Change>, Option<Effect>) {
    let binding = |name: &String, ty, node, kind, shown: &String, uses| Binding {
        name: name.clone(),
        ty,
        node,
        kind,
        initial: None,
        shown: shown.clone(),
        uses,
    };
    let change = match command {
        Command::Input { name, ty, shown } => {
            let (key, sends) = router.select_fresh(b);
            let node = Node::Stream(sends.filter_map(sent).share(b));
            let ty = NodeType::Stream(*ty);
            Change::Bind(binding(name, ty, node, Kind::Input(key), shown, Vec::new()))
        }
        Command::Tick {
            name,
            shown,
            period,
        } => {
            // The clock counts in `i64`, and the graph carries values.
            let (counts, input) = b.input::<i64>();
            let node = Node::Stream(counts.map(Value::Int).share(b));
            let ty = NodeType::Stream(Type::Int);
            let change = binding(name, ty, node, Kind::Tick(input), shown, Vec::new());
            let timer = Effect::StartTimer {
                period: *period,
                input,
            };
            return (Some(Change::Bind(change)), Some(timer));
        }
        Command::Define {
            name,
            ty,
            def,
            shown,
            uses,
        } => {
            let first = def.build(b);
            let (key, redefinitions) = router.select_fresh(b);
            let node = bind(b, first, redefinitions);
            let initial = def.slot(b);
            Change::Bind(Binding {
                initial,
                ..binding(name, *ty, node, Kind::Defined(key), shown, uses.clone())
            })
        }
        Command::Send { .. } => return (None, None),
        Command::Redefine {
            name,
            def,
            shown,
            uses,
            ..
        } => Change::Describe {
            name: name.clone(),
            initial: def.slot(b),
            shown: shown.clone(),
            uses: uses.clone(),
        },
        Command::Defgraph(graph) => Change::Graphdef(graph.clone()),
        Command::Watch { name, node } => {
            let watch = Effect::Watch {
                name: name.clone(),
                node: *node,
            };
            return (Some(Change::Watch(name.clone())), Some(watch));
        }
        Command::Unwatch(name) => {
            let unwatch = Effect::Unwatch(name.clone());
            return (Some(Change::Unwatch(name.clone())), Some(unwatch));
        }
    };
    (Some(change), None)
}

/// The value a command sends to the input its key selected.
#[expect(
    clippy::needless_pass_by_value,
    reason = "a stream's filter_map passes its event by value"
)]
fn sent(command: Rc<Command>) -> Option<Value> {
    match &*command {
        Command::Send { literal, .. } => Some(literal.clone()),
        _ => None,
    }
}

/// The switch under a binding: its select of redefinitions, a construct
/// that builds each, a hold of the current one, and the switch dependents
/// name. Four nodes, besides the definition's own, and a fifth for a
/// stream, whose switch has to be shared to have more than one dependent.
/// The checks gave every redefinition the binding's type.
fn bind(b: &mut BuildContext, first: Node, redefinitions: Stream<Rc<Command>>) -> Node {
    match first {
        Node::Cell(first) => {
            let definitions: Stream<Cell<Value>> =
                redefinitions.construct(b, |b, command| redefinition(&command).build(b).cell());
            Node::Cell(definitions.hold(b, first).switch_cell(b))
        }
        Node::Stream(first) => {
            let definitions: Stream<Shared<Value>> =
                redefinitions.construct(b, |b, command| redefinition(&command).build(b).stream());
            let current = definitions.hold(b, first).switch_stream(b);
            Node::Stream(current.share(b))
        }
    }
}

/// The definition a redefinition carries.
fn redefinition(command: &Command) -> &Def {
    #[expect(
        clippy::unreachable,
        reason = "the router hands a defined binding only commands with its key, and only Redefine carries one"
    )]
    let Command::Redefine { def, .. } = command else {
        unreachable!("portia-repl: the checks sent {command:?} to a defined binding")
    };
    def
}
