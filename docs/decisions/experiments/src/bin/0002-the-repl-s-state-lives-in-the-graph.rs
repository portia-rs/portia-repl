//! ADR 0002, in two parts.
//!
//! **The namespace as a cell, with nothing anchored.** A `cell_loop` of an `Env` that holds cells. A checker snapshots it and
//! resolves names to cells, a construct builds what the checked command
//! says, and an `accumulate` folds what was built back into `Env`. An input
//! is a hold over the command stream's sets for its name, so it has no
//! `Input` token of its own. Nothing is anchored, and no listener carries
//! what was built back out.
//!
//! What it shows: the bindings survive collection because `Env` is traced;
//! dropping one from `Env` frees its node; errors come out as a stream;
//! and none of it depends on the order nodes evaluate in. All of it runs
//! again with `accumulate_mut` closed into a `state_loop`, which changes
//! `Env` in place instead of cloning it, and must print the same.
//!
//! **A timer's own `Input`, with `Env` holding its cell.** A construct
//! builds an input cell, puts the cell in `Env`, and hands the token to the
//! driver as an effect, which starts a timer thread that sends through a
//! `RemoteIo`. See [`timers`].
//!
//! Run it with `-- pump` to send to a dropped binding's input with
//! `Runtime::pump` instead of `try_pump`: a no-op `stale_operations` counts in
//! a release build, and a panic in a debug build.
use std::collections::HashMap;

use portia::prelude::*;
use portia::{BuildContext, CellRef, Input, Trace};

#[derive(Clone, Debug, Trace)]
enum Cmd {
    Input(String, i64),
    /// `name = src + k`.
    Def(String, String, i64),
    Set(String, i64),
    Drop(String),
}

#[derive(Clone, Default, Trace)]
struct Env {
    cells: HashMap<String, Cell<i64>>,
}

/// What the checker hands the construct: names resolved to cells.
#[derive(Clone)]
enum Checked {
    Input(String, i64),
    Def(String, Cell<i64>, i64),
    Drop(String),
    Error(String),
    Nothing,
}

enum Change {
    Bind(String, Cell<i64>),
    Unbind(String),
}

/// How `Env` folds its changes: `accumulate` closed into a `cell_loop`,
/// which clones `Env` on every change, or `accumulate_mut` closed into a
/// `state_loop`, which changes it in place.
#[derive(Clone, Copy, Debug)]
enum Fold {
    Cell,
    State,
}

/// The fold's result, which is what a sample reads.
#[derive(Clone, Copy, Trace)]
enum EnvRef {
    Cell(Cell<Env>),
    State(State<Env>),
}

impl EnvRef {
    fn read(self, graph: &Runtime) -> &Env {
        match self {
            EnvRef::Cell(env) => graph.sample(env),
            EnvRef::State(env) => graph.sample(env),
        }
    }
}

impl Env {
    fn apply(&mut self, change: Change) {
        match change {
            Change::Bind(n, c) => {
                self.cells.insert(n, c);
            }
            Change::Unbind(n) => {
                self.cells.remove(&n);
            }
        }
    }
}

/// Everything but the fold: the commands, the checker over a snapshot of
/// `env`, and the construct that builds what a checked command says.
/// Returns the command input, the changes to fold into `Env`, and the last
/// error.
fn wire(
    b: &mut BuildContext,
    env: impl CellRef<Value = Env>,
) -> (Input<Cmd>, impl Source<Event = Change>, Cell<String>) {
    let (cmds, cmds_in) = b.input::<Cmd>();
    let cmds = cmds.share(b);
    let checked = cmds
        .snapshot(env, |cmd, env: &Env| match cmd {
            Cmd::Input(n, v) => Checked::Input(n, v),
            Cmd::Def(n, src, k) => match env.cells.get(&src) {
                Some(c) => Checked::Def(n, *c, k),
                None => Checked::Error(format!("no binding named {src}")),
            },
            Cmd::Drop(n) => Checked::Drop(n),
            Cmd::Set(..) => Checked::Nothing,
        })
        .share(b);
    let errors = checked
        .filter_map(|c| match c {
            Checked::Error(e) => Some(e),
            _ => None,
        })
        .hold(b, String::new());
    let sets = cmds;
    let changes = checked.construct(b, move |b, c| match c {
        Checked::Input(name, init) => {
            let n = name.clone();
            let cell = sets
                .filter_map(move |c| match c {
                    Cmd::Set(m, v) if m == n => Some(v),
                    _ => None,
                })
                .hold(b, init);
            Some(Change::Bind(name, cell))
        }
        Checked::Def(name, src, k) => Some(Change::Bind(name, src.map_cell(b, move |x| x + k))),
        Checked::Drop(name) => Some(Change::Unbind(name)),
        Checked::Error(_) | Checked::Nothing => None,
    });
    let changes = changes.filter_map(|c| c);
    (cmds_in, changes, errors)
}

fn namespace(fold: Fold, seed: Option<u64>) -> Vec<String> {
    let mut graph = Runtime::local();
    graph.set_shuffle_seed(seed);
    let (cmds_in, env, errors) = graph.build(|b| match fold {
        Fold::Cell => {
            let (env, env_loop) = b.cell_loop::<Env>();
            let (cmds_in, changes, errors) = wire(b, env);
            let next = changes.accumulate(b, Env::default(), |change, env: &Env| {
                let mut env = env.clone();
                env.apply(change);
                env
            });
            env_loop.close(b, next);
            (cmds_in, EnvRef::Cell(env), errors)
        }
        Fold::State => {
            let (env, env_loop) = b.state_loop::<Env>();
            let (cmds_in, changes, errors) = wire(b, env);
            let next = changes
                .accumulate_mut(b, Env::default(), |change, env: &mut Env| env.apply(change));
            env_loop.close(b, next);
            (cmds_in, EnvRef::State(env), errors)
        }
    });
    let s = |s: &str| s.to_string();
    let read = |graph: &Runtime, n: &str| *graph.sample(env.read(graph).cells[n]);
    let mut out = Vec::new();
    out.push(format!(
        "live after the build:             {}",
        live(&mut graph)
    ));
    graph.send(cmds_in, Cmd::Input(s("x"), 1));
    graph.send(cmds_in, Cmd::Def(s("y"), s("x"), 10));
    graph.send(cmds_in, Cmd::Def(s("z"), s("y"), 100));
    out.push(format!(
        "live after x, y and z:            {}",
        live(&mut graph)
    ));
    graph.send(cmds_in, Cmd::Set(s("x"), 5));
    out.push(format!(
        "live after a collection, set x 5: {}",
        live(&mut graph)
    ));
    let (x, y, z) = (read(&graph, "x"), read(&graph, "y"), read(&graph, "z"));
    out.push(format!("x = {x}, y = {y}, z = {z}"));
    graph.send(cmds_in, Cmd::Def(s("w"), s("nope"), 0));
    out.push(format!("error: {}", graph.sample(errors)));
    graph.send(cmds_in, Cmd::Def(s("tmp"), s("z"), 1));
    out.push(format!(
        "live after tmp:                   {}",
        live(&mut graph)
    ));
    graph.send(cmds_in, Cmd::Drop(s("tmp")));
    out.push(format!(
        "live after dropping tmp:          {}",
        live(&mut graph)
    ));
    graph.send(cmds_in, Cmd::Drop(s("z")));
    out.push(format!(
        "live after dropping z:            {}",
        live(&mut graph)
    ));
    graph.send(cmds_in, Cmd::Set(s("x"), 7));
    out.push(format!(
        "x = {}, y = {}",
        read(&graph, "x"),
        read(&graph, "y")
    ));
    out
}

/// Live nodes after a collection.
fn live(graph: &mut Runtime) -> usize {
    graph.collect_garbage();
    graph.live_nodes()
}

fn main() {
    let pump = std::env::args().nth(1).as_deref() == Some("pump");
    let seeds = [Some(0), Some(1), Some(7), Some(42), Some(1 << 40)];
    let plain = namespace(Fold::Cell, None);
    for line in &plain {
        println!("{line}");
    }
    for seed in seeds {
        assert_eq!(namespace(Fold::Cell, seed), plain, "under {seed:?}");
    }
    println!("the same under shuffle seeds {seeds:?}");
    for seed in [None].into_iter().chain(seeds) {
        assert_eq!(
            namespace(Fold::State, seed),
            plain,
            "state_loop under {seed:?}"
        );
    }
    println!("the same with accumulate_mut in a state_loop, under each of them");
    println!();
    let plain = timers::run(None, pump);
    for line in &plain {
        println!("{line}");
    }
    for seed in seeds {
        assert_eq!(timers::run(seed, pump), plain, "under {seed:?}");
    }
    println!("the same under shuffle seeds {seeds:?}");
}

/// Does a timer's own `Input` stay usable once `Env` holds its cell, and what
/// does a send do after the binding leaves `Env`?
///
/// `input_cell` is two nodes, an input and a hold over it. `Env` holds the
/// hold, and the hold depends on the input, so collection should reach the
/// input through it. One token goes out anchored, and the driver drops the
/// anchor at once; another goes out never anchored. For contrast, a third
/// token goes out with no cell in `Env` at all.
mod timers {
    use std::cell::RefCell;
    use std::collections::HashMap;
    use std::rc::Rc;
    use std::sync::mpsc;
    use std::thread;

    use portia::prelude::*;
    use portia::{Anchored, Input, PumpError, RemoteIo, Trace};

    #[derive(Clone, Debug, Trace)]
    enum Cmd {
        /// A tick binding: an input cell in `Env`, its token handed out,
        /// anchored or not.
        Tick(String, bool),
        /// A token handed out with no cell in `Env`.
        Unheld,
        Drop(String),
    }

    #[derive(Clone, Default, Trace)]
    struct Env {
        cells: HashMap<String, Cell<i64>>,
    }

    /// What the construct hands the driver.
    enum Effect {
        Anchored(Anchored<Input<i64>>),
        Raw(Input<i64>),
    }

    enum Change {
        Bind(String, Cell<i64>),
        Unbind(String),
    }

    /// A timer thread that sends the next count when told, as the REPL's
    /// `ManualClock` does.
    struct Timer {
        step: mpsc::Sender<()>,
        queued: mpsc::Receiver<bool>,
    }

    impl Timer {
        fn start(remote: RemoteIo, input: Input<i64>) -> Timer {
            let (step, steps) = mpsc::channel();
            let (queued_by, queued) = mpsc::channel();
            thread::spawn(move || {
                for count in 1.. {
                    if steps.recv().is_err() {
                        break;
                    }
                    let ok = remote.send(input, count).is_ok();
                    if queued_by.send(ok).is_err() {
                        break;
                    }
                }
            });
            Timer { step, queued }
        }

        /// Sends the next count, and returns once it's queued.
        fn fire(&self) {
            self.step.send(()).expect("the timer is running");
            let queued = self.queued.recv().expect("the timer answered");
            assert!(queued, "RemoteIo::send refused at queue time");
        }
    }

    pub fn run(seed: Option<u64>, pump: bool) -> Vec<String> {
        let mut graph = Runtime::local();
        graph.set_shuffle_seed(seed);
        let (cmds_in, env, effects) = graph.build(|b| {
            let (cmds, cmds_in) = b.input::<Cmd>();
            let (_env, env_loop) = b.cell_loop::<Env>();
            let made = cmds.construct(b, |b, cmd| match cmd {
                Cmd::Tick(name, anchored) => {
                    let (cell, input) = b.input_cell(0i64);
                    let effect = if anchored {
                        Effect::Anchored(b.anchor(input))
                    } else {
                        Effect::Raw(input)
                    };
                    (Some(Change::Bind(name, cell)), Some(effect))
                }
                Cmd::Unheld => {
                    let (_cell, input) = b.input_cell(0i64);
                    (None, Some(Effect::Raw(input)))
                }
                Cmd::Drop(name) => (Some(Change::Unbind(name)), None),
            });
            // The anchor isn't `Clone`, so the halves are split, not shared.
            let (changes, effects) = made.unzip(b);
            let env =
                changes
                    .filter_map(|c| c)
                    .accumulate(b, Env::default(), |change, env: &Env| {
                        let mut env = env.clone();
                        match change {
                            Change::Bind(n, c) => {
                                env.cells.insert(n, c);
                            }
                            Change::Unbind(n) => {
                                env.cells.remove(&n);
                            }
                        }
                        env
                    });
            env_loop.close(b, env);
            (cmds_in, env, effects.filter_map(|e| e).node(b))
        });
        let inbox: Rc<RefCell<Vec<Effect>>> = Rc::default();
        let sink = inbox.clone();
        graph
            .listen(effects, move |e| sink.borrow_mut().push(e))
            .keep();

        // The driver: take the token, start the timer, and drop any anchor.
        let start = |graph: &mut Runtime, cmd: Cmd| -> Timer {
            graph.send(cmds_in, cmd);
            let input = match inbox.borrow_mut().pop().expect("an effect") {
                Effect::Anchored(anchored) => *anchored,
                Effect::Raw(input) => input,
            };
            Timer::start(graph.remote_io(), input)
        };
        let read = |graph: &Runtime, n: &str| *graph.sample(graph.sample(env).cells[n]);
        let tick = |graph: &mut Runtime, timer: &Timer| -> Result<(), PumpError> {
            timer.fire();
            graph.try_pump()
        };

        let mut out = Vec::new();
        let anchored = start(&mut graph, Cmd::Tick("a".into(), true));
        let raw = start(&mut graph, Cmd::Tick("r".into(), false));
        for round in 1..=3 {
            graph.collect_garbage();
            let ra = tick(&mut graph, &anchored);
            graph.collect_garbage();
            let rr = tick(&mut graph, &raw);
            out.push(format!(
                "round {round}: anchored, anchor dropped = {} {ra:?}; never anchored = {} {rr:?}",
                read(&graph, "a"),
                read(&graph, "r"),
            ));
        }
        graph.collect_garbage();
        out.push(format!("live with both ticks:    {}", graph.live_nodes()));
        graph.send(cmds_in, Cmd::Drop("a".into()));
        graph.collect_garbage();
        out.push(format!("live after dropping one: {}", graph.live_nodes()));
        if pump {
            anchored.fire();
            graph.pump();
            out.push(format!(
                "a tick for the dropped binding, pump: stale operations {}",
                graph.stale_operations()
            ));
        } else {
            let r = tick(&mut graph, &anchored);
            out.push(format!("a tick for the dropped binding, try_pump: {r:?}"));
        }
        let r = tick(&mut graph, &raw);
        out.push(format!(
            "the other still ticks: {} {r:?}",
            read(&graph, "r")
        ));
        let unheld = start(&mut graph, Cmd::Unheld);
        graph.collect_garbage();
        let r = tick(&mut graph, &unheld);
        out.push(format!(
            "a token Env doesn't hold, after a collection: {r:?}"
        ));
        out
    }
}
