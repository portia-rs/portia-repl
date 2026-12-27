//! The commands: the table [`interpret`] dispatches through, and the
//! help each command and function shows. Help is written as Markdown:
//! parameter names and code in backticks, examples indented four spaces.
//!
//! Every command's name, and every help topic, is reserved: no binding or
//! defgraph can take one, so `(help name)` always means one thing.

use std::fmt::Write;

use crate::read::Form;
use crate::registry::{self, Function};

use crate::check::{Checked, arrow};
use crate::env::Env;

use super::{Step, def, defgraph, defn, graph, input, send, tick, unwatch, watch};

/// A command, its help, and what runs it.
pub(super) struct Spec {
    name: &'static str,
    /// The command with named arguments, such as `(def name expr)`.
    usage: &'static str,
    /// One line, for `(help commands)`.
    summary: &'static str,
    /// The lines of `(help name)`, after the usage.
    detail: &'static [&'static str],
    /// The fewest and the most arguments it takes.
    arity: (usize, usize),
    /// Runs it, with a count of arguments in `arity`.
    run: fn(&Env, &[Form]) -> Checked<Step>,
}

const COMMANDS: &[Spec] = &[
    Spec {
        name: "input",
        usage: "(input name type)",
        summary: "declare an input stream",
        detail: &[
            "Declares an input stream named `name`, which carries values of `type`:",
            "`Int`, `Bool` or `Str`. It has no value until `(send name literal)`",
            "sends it one, and then only for that instant: a `hold` keeps its latest",
            "value in a cell. An input cannot be redefined.",
            "",
            "    (input clicks Int)",
            "    (def n (hold clicks 0))",
        ],
        arity: (2, 2),
        run: |env, args| input(env, &args[0], &args[1]),
    },
    Spec {
        name: "tick",
        usage: "(tick name ms)",
        summary: "an `Int` stream a timer counts on, once every `ms`",
        detail: &[
            "Declares an `Int` stream named `name`, which a timer sends 1, 2, 3,",
            "..., one every `ms` milliseconds, each a transaction of its own. Only",
            "its timer sends to it. Hold it for a cell of the count.",
            "",
            "    (tick t 1000)",
            "    (def n (hold t 0))",
        ],
        arity: (2, 2),
        run: |env, args| tick(env, &args[0], &args[1]),
    },
    Spec {
        name: "send",
        usage: "(send name literal)",
        summary: "send an event to an input stream",
        detail: &[
            "Sends `literal` to the input stream `name`, in a transaction of its",
            "own. `literal` must have the type the stream carries.",
            "",
            "    (send clicks 1)",
        ],
        arity: (2, 2),
        run: |env, args| send(env, &args[0], &args[1]),
    },
    Spec {
        name: "def",
        usage: "(def name expr)",
        summary: "bind `name` to an expression, or rebind it",
        detail: &[
            "Binds `name` to `expr`. `expr` can be a literal, a binding's name,",
            "one of the forms `(help fns)` lists, or a defgraph's call",
            "`(g arg ...)`. Their arguments are expressions too. Each one builds",
            "nodes, and only `name` is a binding.",
            "",
            "Redefining a name swaps its definition in place, under anything",
            "running, and everything downstream follows. The type must stay the",
            "same, and the new definition must not make a cycle.",
            "",
            "    (def y (lift (fn [a] (add a 1)) x))",
            "    (def label (lift (fn [n] (if (eq (mod n 3) 0) \"Fizz\" (str n))) x))",
        ],
        arity: (2, 2),
        run: |env, args| def(env, &args[0], &args[1]),
    },
    Spec {
        name: "defgraph",
        usage: "(defgraph name [param ...] expr)",
        summary: "name a piece of graph, built afresh at each call",
        detail: &[
            "Names `expr`, which a call `(name arg ...)` builds afresh, with each",
            "argument for its parameter. The body names only its parameters; its",
            "types are checked at each call. Each argument is built once, however",
            "often the body names it. A defgraph cannot be redefined, since what was",
            "built from it would not follow.",
            "",
            "    (defgraph word-for-mod-n [x n word]",
            "      (lift (fn [x n word] (if (eq (mod x n) 0) word \"\")) x n word))",
            "    (def fizz (word-for-mod-n x 3 \"Fizz\"))",
        ],
        arity: (3, 3),
        run: |env, args| defgraph(env, &args[0], &args[1], &args[2]),
    },
    Spec {
        name: "defn",
        usage: "(defn name [param ...] expr)",
        summary: "name a function of values, for a `fn` to call",
        detail: &[
            "Names a function, which any `fn` or other `defn` can call as",
            "`(name arg ...)`. `expr` is what a `fn`'s body is: it names only the",
            "parameters, and computes a value. It decides their types, and one it",
            "leaves open is written with its type, as `(a Int)`.",
            "",
            "Redefining one reaches everything that calls it, and rebuilds none of",
            "it, so a `hold` keeps its state. While anything calls it, its type",
            "must stay the same. It can't call itself, even through another.",
            "",
            "A `defgraph` names a piece of graph, and a `defn` what runs inside a",
            "node of one.",
            "",
            "    (defn word [x n w] (if (eq (mod x n) 0) w \"\"))",
            "    (defn same [(a Int) b] (eq a b))",
            "    (def fizz (lift word x 3 \"Fizz\"))",
        ],
        arity: (3, 3),
        run: |env, args| defn(env, &args[0], &args[1], &args[2]),
    },
    Spec {
        name: "watch",
        usage: "(watch name)",
        summary: "print a cell's value now and at every step, or a stream's events",
        detail: &[
            "Prints `name = value` now, and again at every step of `name`. If",
            "`name` is a stream it has no value now, so it prints only when it",
            "fires.",
            "",
            "    (watch label)",
        ],
        arity: (1, 1),
        run: |env, args| watch(env, &args[0]),
    },
    Spec {
        name: "unwatch",
        usage: "(unwatch name)",
        summary: "stop printing a binding's value",
        detail: &[
            "Stops the printing `(watch name)` started. `name` stays bound, and",
            "can be watched again.",
            "",
            "    (unwatch label)",
        ],
        arity: (1, 1),
        run: |env, args| unwatch(env, &args[0]),
    },
    Spec {
        name: "graph",
        usage: "(graph)",
        summary: "list every defgraph, defn and binding",
        detail: &[
            "Lists every defgraph as written, then every defn and every binding as",
            "`name : Type = definition`, each in the order they were made.",
        ],
        arity: (0, 0),
        run: |env, _| Ok(graph(env)),
    },
    Spec {
        name: "help",
        usage: "(help topic)",
        summary: "this help",
        detail: &[
            "`(help)` lists the topics. `(help commands)` and `(help fns)` list",
            "the commands and the functions, `(help all)` both, and `(help name)`",
            "shows one in detail. The topic names and the command names are",
            "reserved, so no binding, defgraph or defn can take them.",
        ],
        arity: (0, 1),
        run: |env, args| help(env, args.first()),
    },
];

/// A form a graph expression is built from, besides a defgraph's call: its
/// help, as a command's.
struct Syntax {
    name: &'static str,
    usage: &'static str,
    summary: &'static str,
    detail: &'static [&'static str],
}

const FORMS: &[Syntax] = &[
    Syntax {
        name: "lift",
        usage: "(lift (fn [param ...] expr) cell ...)",
        summary: "a cell of `expr`, over the values of the cells",
        detail: &[
            "A cell whose value is `expr`, with each parameter the value of its",
            "cell, in order. It steps whenever one of them does. The cells are",
            "graph expressions: bindings, literals, lifts and defgraph calls, one",
            "to five of them. However big `expr` is, the lift is one node, and its",
            "function is one more.",
            "",
            "    (lift (fn [a] (add a 1)) x)",
            "    (lift (fn [n w] (if (eq (mod n 3) 0) w (str n))) x \"Fizz\")",
        ],
    },
    Syntax {
        name: "map",
        usage: "(map (fn [param] expr) stream)",
        summary: "a stream of `expr`, over the stream's events",
        detail: &[
            "A stream that fires whenever `stream` does, with `expr`, whose",
            "parameter is the event.",
            "",
            "    (map (fn [e] (mul e 2)) clicks)",
        ],
    },
    Syntax {
        name: "snapshot",
        usage: "(snapshot (fn [param ...] expr) stream cell ...)",
        summary: "a map that also reads the values of cells",
        detail: &[
            "A stream that fires whenever `stream` does, and only then, with",
            "`expr`. Its first parameter is the event, and the rest are the values",
            "of the cells, one to five of them, in order. A cell that steps in the",
            "same instant is read as it was before.",
            "",
            "    (snapshot (fn [e n] (add e n)) clicks x)",
        ],
    },
    Syntax {
        name: "filter",
        usage: "(filter (fn [param ...] expr) stream cell ...)",
        summary: "the stream's events for which `expr` is true",
        detail: &[
            "A stream of the events of `stream` for which `expr`, a `Bool`, is",
            "true. Its first parameter is the event. Any others are the values of",
            "the cells, up to five, read as a `snapshot` reads them.",
            "",
            "    (filter (fn [e] (gt e 0)) clicks)",
            "    (filter (fn [e open] open) clicks gate)",
        ],
    },
    Syntax {
        name: "merge",
        usage: "(merge (fn [left right] expr) stream stream)",
        summary: "the events of both streams, with `expr` where both fire",
        detail: &[
            "A stream of the events of both streams, which carry the same type.",
            "When both fire in one instant it fires once, with `expr`; when one",
            "does, its event passes through and the fn isn't called.",
            "",
            "    (merge (fn [a b] (add a b)) clicks taps)",
            "    (merge (fn [a b] a) clicks taps)   ; clicks win",
        ],
    },
    Syntax {
        name: "hold",
        usage: "(hold stream initial)",
        summary: "a cell of the stream's latest event, starting at `initial`",
        detail: &[
            "A cell that starts at `initial` and steps to each event of `stream`,",
            "which carries values of the same type. A hold keeps state, so it can",
            "only be the whole of a `def`, never part of another expression.",
            "",
            "`initial` is a literal, a `sample` or a `default`. Redefining a hold",
            "starts it again, so it also says what happens to the state:",
            "",
            "    (def n (hold clicks 0))",
            "    (def n (hold taps (sample n)))    ; keep it",
            "    (def n (hold taps (default n)))   ; reset it to where it started",
            "",
            "A hold can read itself through a `snapshot` or a `filter`, which see",
            "its value from before the event. That's how to accumulate:",
            "",
            "    (def sum (hold (snapshot (fn [e sum] (add e sum)) clicks sum) 0))",
        ],
    },
    Syntax {
        name: "sample",
        usage: "(sample cell)",
        summary: "the cell's value now, for a hold to start at",
        detail: &[
            "The value the binding `cell` has when the hold is built. It's read",
            "once: the hold doesn't follow `cell`, so a hold can sample itself, to",
            "keep its state when it's redefined. A sample is only ever a hold's",
            "initial value.",
            "",
            "    (def n (hold taps (sample n)))",
        ],
    },
    Syntax {
        name: "default",
        usage: "(default hold)",
        summary: "the value the hold started at, for a hold to start at",
        detail: &[
            "The initial value of the binding `hold`, as its current definition",
            "gave it. If that was a `sample`, it's the value sampled. A default is",
            "only ever a hold's initial value.",
            "",
            "    (def n (hold taps (default n)))",
        ],
    },
    Syntax {
        name: "fn",
        usage: "(fn [param ...] expr)",
        summary: "a function of values, in a combinator's function slot",
        detail: &[
            "A function of its parameters' values. `expr` names only the",
            "parameters, and calls the functions `(help fns)` lists, your defns",
            "among them. A fn is only ever the function of a `lift`, `map`,",
            "`snapshot`, `filter` or `merge`: it isn't a value, and can't be bound.",
            "",
            "The name of one of those functions, or of a `defn`, can go where a fn",
            "does: `(lift add x y)` is `(lift (fn [a b] (add a b)) x y)`.",
            "",
            "    (fn [a b] (add a (mul a b)))",
        ],
    },
];

/// The topics of `help` besides a command's or a function's name.
const TOPICS: [&str; 3] = ["commands", "fns", "all"];

/// What a bare `(help)` prints.
const INDEX: [[&str; 2]; 4] = [
    ["(help commands)", "every command, one line each"],
    [
        "(help fns)",
        "every form and function, and your defns and defgraphs",
    ],
    ["(help all)", "both lists"],
    ["(help name)", "one command or function in detail"],
];

/// Why no binding or defgraph can take `name`, if none can.
pub(crate) fn reserved(name: &str) -> Option<&'static str> {
    if COMMANDS.iter().any(|command| command.name == name) {
        Some("a command")
    } else if FORMS.iter().any(|form| form.name == name) {
        Some("a form")
    } else if TOPICS.contains(&name) {
        Some("a help topic")
    } else {
        None
    }
}

/// One command: a list whose head names it, with the count of arguments
/// it takes, checked against `env`.
pub(crate) fn interpret(env: &Env, form: &Form) -> Checked<Step> {
    let cannot = || format!("cannot read `{form}`: a command is a list, such as `(help)`");
    let Form::List(forms) = form else {
        return Err(cannot());
    };
    let Some((Form::Symbol(head), args)) = forms.split_first() else {
        return Err(cannot());
    };
    let Some(command) = COMMANDS.iter().find(|command| command.name == head) else {
        return Err(format!(
            "no command named {head}; `(help commands)` lists them"
        ));
    };
    let (fewest, most) = command.arity;
    if !(fewest..=most).contains(&args.len()) {
        let takes = if fewest == most {
            fewest.to_string()
        } else {
            format!("{fewest} or {most}")
        };
        return Err(format!(
            "{head} takes {takes} arguments, not {}: {}",
            args.len(),
            command.usage
        ));
    }
    (command.run)(env, args)
}

/// `(help)`, `(help commands)`, `(help fns)`, `(help all)` or
/// `(help name)`.
fn help(env: &Env, topic: Option<&Form>) -> Checked<Step> {
    let Some(topic) = topic else {
        return Ok(Step::Say(table(INDEX.map(|row| row.map(String::from)))));
    };
    let Form::Symbol(name) = topic else {
        return Err(format!("{topic} is not a topic; `(help)` lists them"));
    };
    let lines = match name.as_str() {
        "commands" => commands(),
        "fns" => fns(env),
        "all" => {
            let mut lines = commands();
            lines.push(String::new());
            lines.extend(fns(env));
            lines
        }
        name => detail(env, name).ok_or_else(|| {
            format!("no command or function named {name}; `(help)` lists the topics")
        })?,
    };
    Ok(Step::Say(lines))
}

/// The forms, then the registry's functions, then the defns, then the
/// defgraphs, apart.
fn fns(env: &Env) -> Vec<String> {
    let mut lines = table(
        FORMS
            .iter()
            .map(|form| vec![form.usage.to_string(), form.summary.to_string()]),
    );
    lines.push(String::new());
    let mut rows = Vec::new();
    let mut functions = registry::all().iter().peekable();
    while let Some(first) = functions.next() {
        rows.push(vec![
            first.doc.usage.to_string(),
            typed(first),
            first.doc.summary.to_string(),
        ]);
        while let Some(overload) = functions.next_if(|f| f.name == first.name) {
            rows.push(vec![String::new(), typed(overload), String::new()]);
        }
    }
    lines.extend(table(rows));
    let defns = env.defns();
    if !defns.is_empty() {
        lines.push(String::new());
        lines.extend(table(
            defns
                .iter()
                .map(|defn| vec![defn.usage(), arrow(&defn.types, defn.result)]),
        ));
    }
    let graphdefs = env.graphdefs();
    if !graphdefs.is_empty() {
        lines.push(String::new());
        lines.extend(table(
            graphdefs
                .iter()
                .map(|graph| vec![graph.usage(), "defgraph".to_string()]),
        ));
    }
    lines
}

/// `(help name)` of a command, a function, a defn, or a defgraph.
fn detail(env: &Env, name: &str) -> Option<Vec<String>> {
    if let Some(command) = COMMANDS.iter().find(|command| command.name == name) {
        let mut lines = vec![command.usage.to_string(), String::new()];
        lines.extend(command.detail.iter().map(ToString::to_string));
        return Some(lines);
    }
    if let Some(form) = FORMS.iter().find(|form| form.name == name) {
        let mut lines = vec![form.usage.to_string(), String::new()];
        lines.extend(form.detail.iter().map(ToString::to_string));
        return Some(lines);
    }
    let mut functions = registry::named(name).peekable();
    if let Some(first) = functions.peek() {
        let mut lines = vec![first.doc.usage.to_string()];
        let detail = first.doc.detail;
        lines.extend(functions.map(|f| format!("    {}", typed(f))));
        lines.push(String::new());
        lines.extend(detail.iter().map(ToString::to_string));
        return Some(lines);
    }
    if let Some(defn) = env.defn(name) {
        return Some(vec![
            defn.usage(),
            format!("    {}", arrow(&defn.types, defn.result)),
            String::new(),
            format!("    (defn {name} {})", defn.shown),
        ]);
    }
    let graph = env.graphdef(name)?;
    Some(vec![
        graph.usage(),
        String::new(),
        format!("    {}", graph.shown),
    ])
}

/// The space between two columns.
const GAP: &str = "   ";

/// `(help commands)`.
fn commands() -> Vec<String> {
    table(
        COMMANDS
            .iter()
            .map(|command| vec![command.usage.to_string(), command.summary.to_string()]),
    )
}

/// A signature with its result, as `(Int, Int) -> Bool`.
fn typed(f: &Function) -> String {
    arrow(f.params, f.result)
}

/// Rows of cells, each column but the last padded to its widest cell.
fn table<R: IntoIterator<Item = String>>(rows: impl IntoIterator<Item = R>) -> Vec<String> {
    let rows: Vec<Vec<String>> = rows
        .into_iter()
        .map(|row| row.into_iter().collect())
        .collect();
    let columns = rows.iter().map(Vec::len).max().unwrap_or(0);
    let widths: Vec<usize> = (0..columns.saturating_sub(1))
        .map(|i| rows.iter().map(|row| row[i].len()).max().unwrap_or(0))
        .collect();
    rows.iter()
        .map(|row| {
            let mut line = String::new();
            for (i, cell) in row.iter().enumerate() {
                match widths.get(i) {
                    // Writing to a `String` can't fail.
                    Some(width) => drop(write!(line, "{cell:<width$}{GAP}")),
                    None => line.push_str(cell),
                }
            }
            line.trim_end().to_string()
        })
        .collect()
}
