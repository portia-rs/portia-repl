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
//! name the switch, never the definition behind it. A defn is bound the same
//! way, over a cell of its function.

use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

use portia::{BuildContext, Builder, Cell, Input, Lift, Runtime, Shared, Source, Stream, Trace};

use crate::env::{Binding, Change, Defn, Env, Graphdef, Kind, Redefn};
use crate::func::Func;
use crate::interpret::{line, split};
use crate::route::{Key, Router};
use crate::ty::{Node, NodeType, Type, Value};

/// What a `def` asks the graph to build: a tree whose leaves are bindings,
/// literals and parameters, and whose inner nodes are combinators and
/// `defgraph` calls. A hold can only be the root.
#[derive(Debug)]
pub enum Def {
    /// A function lifted over cells, each a definition of its own.
    Lift(Callable, Vec<Def>),
    /// A function of each of a stream's events and the values of cells: a
    /// `snapshot`, or a `map` if there are none.
    Snapshot(Callable, Box<Def>, Vec<Def>),
    /// The events of a stream that a function of each, and of the values of
    /// cells, says to keep.
    Filter(Callable, Box<Def>, Vec<Def>),
    /// The events of two streams, with a function to make one of two that
    /// are simultaneous.
    Merge(Callable, Box<Def>, Box<Def>),
    /// A stream held in a cell.
    Hold(Box<Def>, Initial),
    /// A `defgraph` called with arguments: each is built once, and the
    /// body's [`Param`](Def::Param)s share it.
    Call(Vec<Def>, Box<Def>),
    /// An argument of the innermost call, by position. Outside a call, the
    /// one parameter is the binding being defined, which only a new hold can
    /// name.
    Param(usize),
    /// An existing binding.
    Binding(Node),
    /// A literal, to make a constant of.
    Literal(Value),
}

/// A `fn` or the function of a `defn`: its body, compiled, and the cells
/// of the `defn`s it calls, in the order the body numbers them.
#[derive(Debug)]
pub struct Lambda {
    pub func: Func,
    pub callees: Vec<Cell<Func>>,
}

impl Lambda {
    /// Builds the function's cell: a constant, and a lift for each callee
    /// that links it in. So the cell steps when a callee does, and there's no
    /// limit to how many a function has, as one lift over them all would have.
    fn build(&self, b: &mut BuildContext) -> Cell<Func> {
        let func = b.constant(self.func.clone());
        self.callees
            .iter()
            .fold(func, |func, &callee| (func, callee).lift(b, Func::link))
    }
}

/// What's in a combinator's function slot.
#[derive(Debug)]
pub enum Callable {
    /// A `fn`, or a registry function by name.
    Lambda(Lambda),
    /// A `defn` by name: the slot is its own cell.
    Defn(Cell<Func>),
}

impl Callable {
    /// The function's cell, which is built unless it's a `defn`'s.
    fn build(&self, b: &mut BuildContext) -> Cell<Func> {
        match self {
            Callable::Lambda(lambda) => lambda.build(b),
            Callable::Defn(func) => *func,
        }
    }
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
    /// Builds the definition's node: one for each combinator, or two for a
    /// merge, its function, a link for each `defn` that calls, and each
    /// literal in it, and none for a binding it names. The nodes under the
    /// top one are plain, with no binding's switch: nothing names them, so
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
                let func = func.build(b);
                let args = build_all(b, args, params);
                let args: Vec<_> = args.into_iter().map(Node::cell).collect();
                Node::Cell(lift(b, func, &args))
            }
            Def::Snapshot(func, stream, cells) => {
                let call = |args: Vec<Value>, func: &Func| Some(func.call(&args));
                Node::Stream(over_events(b, params, (func, stream, cells), call))
            }
            Def::Filter(func, stream, cells) => {
                let keep = |mut args: Vec<Value>, func: &Func| {
                    func.call(&args).bool().then(|| args.swap_remove(0))
                };
                Node::Stream(over_events(b, params, (func, stream, cells), keep))
            }
            Def::Merge(func, left, right) => {
                let func = func.build(b);
                let left = left.build_with(b, params).stream();
                let right = right.build_with(b, params).stream();
                Node::Stream(merge(b, func, left, right))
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

/// What `fire` makes, if anything, of each event of a stream and the values
/// the cells had at the start of its transaction, which it's given with the
/// function: one node, which only the stream fires, and the function's.
///
/// Portia's `snapshot` reads one cell and is no node of its own, so this
/// chains one for each cell, gathering the values, and a last for the
/// function.
fn over_events(
    b: &mut BuildContext,
    params: &[Node],
    (func, stream, cells): (&Callable, &Def, &[Def]),
    fire: impl Fn(Vec<Value>, &Func) -> Option<Value> + 'static,
) -> Shared<Value> {
    fn gather(mut args: Vec<Value>, value: &Value) -> Vec<Value> {
        args.push(value.clone());
        args
    }
    let func = func.build(b);
    let args = stream
        .build_with(b, params)
        .stream()
        .map(|event| vec![event]);
    let cells = build_all(b, cells, params);
    let cells: Vec<_> = cells.into_iter().map(Node::cell).collect();
    match *cells {
        [] => fired(b, args, func, fire),
        [c1] => fired(b, args.snapshot(c1, gather), func, fire),
        [c1, c2] => {
            let args = args.snapshot(c1, gather).snapshot(c2, gather);
            fired(b, args, func, fire)
        }
        [c1, c2, c3] => {
            let args = args.snapshot(c1, gather).snapshot(c2, gather);
            fired(b, args.snapshot(c3, gather), func, fire)
        }
        [c1, c2, c3, c4] => {
            let args = args.snapshot(c1, gather).snapshot(c2, gather);
            let args = args.snapshot(c3, gather).snapshot(c4, gather);
            fired(b, args, func, fire)
        }
        [c1, c2, c3, c4, c5] => {
            let args = args.snapshot(c1, gather).snapshot(c2, gather);
            let args = args.snapshot(c3, gather).snapshot(c4, gather);
            fired(b, args.snapshot(c5, gather), func, fire)
        }
        #[expect(
            clippy::unreachable,
            reason = "the checks give a snapshot or a filter at most five cells, and a map none"
        )]
        _ => unreachable!("portia-repl: a function of {} cells", cells.len()),
    }
}

/// The end of a chain that gathers a function's arguments: the node.
fn fired(
    b: &mut BuildContext,
    args: impl Source<Event = Vec<Value>> + 'static,
    func: Cell<Func>,
    fire: impl Fn(Vec<Value>, &Func) -> Option<Value> + 'static,
) -> Shared<Value> {
    args.snapshot(func, fire).filter_map(|fired| fired).share(b)
}

/// The events of both streams, and one from the function in `func` where
/// both fire: three nodes, with the function's. Portia's `merge` can't read
/// a cell, so it only pairs what's simultaneous, and a snapshot of the
/// function, in the node that shares the result, does the rest.
fn merge(
    b: &mut BuildContext,
    func: Cell<Func>,
    left: Shared<Value>,
    right: Shared<Value>,
) -> Shared<Value> {
    let right = right.map(|event| vec![event]);
    left.map(|event| vec![event])
        .merge(b, right, |mut both, right| {
            both.extend(right);
            both
        })
        .snapshot(func, |mut events, func: &Func| {
            if events.len() == 1 {
                events.swap_remove(0)
            } else {
                func.call(&events)
            }
        })
        .share(b)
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
        calls: Vec<String>,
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
        calls: Vec<String>,
    },
    /// A defgraph, which builds nothing.
    Defgraph(Graphdef),
    /// A named function of values.
    Defn(NewDefn),
    /// A new function for the defn whose key this is, and what else that
    /// changes.
    Redefn {
        key: Key,
        lambda: Lambda,
        change: Redefn,
    },
    /// A watch on a binding's node, whose listener the REPL adds.
    Watch { name: String, node: Node },
    /// The end of a watch, whose listener the REPL removes.
    Unwatch(String),
}

/// A `defn` to make.
#[derive(Debug)]
pub struct NewDefn {
    pub name: String,
    pub params: Vec<String>,
    pub types: Vec<Type>,
    pub result: Type,
    pub lambda: Lambda,
    pub shown: String,
    pub uses: Vec<String>,
}

impl NewDefn {
    /// Builds the defn, over a switch that its redefinitions move.
    fn bind(&self, b: &mut BuildContext, router: &Router<Command>) -> Defn {
        let first = self.lambda.build(b);
        let (key, redefinitions) = router.select_fresh(b);
        let func = switched(b, first, redefinitions, |b, command| {
            refunction(command).build(b)
        });
        Defn {
            name: self.name.clone(),
            params: self.params.clone(),
            types: self.types.clone(),
            result: self.result,
            func,
            key,
            shown: self.shown.clone(),
            uses: self.uses.clone(),
        }
    }
}

impl Command {
    /// The key of the binding or defn this command is for, if it's for one that
    /// exists.
    fn key(&self) -> Option<Key> {
        match self {
            Command::Send { key, .. }
            | Command::Redefine { key, .. }
            | Command::Redefn { key, .. } => Some(*key),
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
        calls: Vec::new(),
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
            calls,
        } => {
            let (key, redefinitions) = router.select_fresh(b);
            let node = if let Def::Hold(..) = def {
                // A new hold may read itself, before there's a node to name.
                // If it does, it keeps the loop's node until it's redefined.
                let (itself, itself_loop) = b.cell_loop::<Value>();
                let first = def.build_with(b, &[Node::Cell(itself)]);
                let node = bind(b, first, redefinitions);
                itself_loop.close(b, node.cell());
                node
            } else {
                let first = def.build(b);
                bind(b, first, redefinitions)
            };
            let initial = def.slot(b);
            Change::Bind(Binding {
                initial,
                calls: calls.clone(),
                ..binding(name, *ty, node, Kind::Defined(key), shown, uses.clone())
            })
        }
        Command::Send { .. } => return (None, None),
        Command::Redefine {
            name,
            def,
            shown,
            uses,
            calls,
            ..
        } => Change::Describe {
            name: name.clone(),
            initial: def.slot(b),
            shown: shown.clone(),
            uses: uses.clone(),
            calls: calls.clone(),
        },
        Command::Defgraph(graph) => Change::Graphdef(graph.clone()),
        Command::Defn(defn) => Change::Defn(defn.bind(b, router)),
        Command::Redefn { change, .. } => Change::Redefn(change.clone()),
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
        Node::Cell(first) => Node::Cell(switched(b, first, redefinitions, |b, command| {
            redefinition(command).build(b).cell()
        })),
        Node::Stream(first) => {
            let definitions: Stream<Shared<Value>> =
                redefinitions.construct(b, |b, command| redefinition(&command).build(b).stream());
            let current = definitions.hold(b, first).switch_stream(b);
            Node::Stream(current.share(b))
        }
    }
}

/// [`bind`], for a cell of anything: a binding's of values, or a defn's of
/// its function.
fn switched<T: Trace + 'static>(
    b: &mut BuildContext,
    first: Cell<T>,
    redefinitions: Stream<Rc<Command>>,
    build: fn(&mut BuildContext, &Command) -> Cell<T>,
) -> Cell<T> {
    let definitions: Stream<Cell<T>> =
        redefinitions.construct(b, move |b, command| build(b, &command));
    definitions.hold(b, first).switch_cell(b)
}

/// The function a defn's redefinition carries.
fn refunction(command: &Command) -> &Lambda {
    #[expect(
        clippy::unreachable,
        reason = "the router hands a defn only commands with its key, and only Redefn carries one"
    )]
    let Command::Redefn { lambda, .. } = command else {
        unreachable!("portia-repl: the checks sent {command:?} to a defn")
    };
    lambda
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
