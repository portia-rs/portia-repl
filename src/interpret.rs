//! What a line means: read, then each command a function of the [`Env`] it
//! checks against, returning the [`Step`] it asks for. Nothing here touches
//! the graph, the clock or the output: the graph runs it in a snapshot of
//! `Env`, and [`Repl::perform`](crate::Repl::perform) does the effects.

use std::rc::Rc;
use std::time::Duration;

use crate::check::{self, Checked, cycle, fresh, literal_of, lookup, params_of, shape, uses};
use crate::env::{Binding, Env, Graphdef, Kind};
use crate::graph::{Command, Effect};
use crate::read::{Form, read};
use crate::registry;
use crate::route::Key;
use crate::ty::{NodeType, Type, Value};

mod commands;

pub(crate) use commands::{interpret, reserved};

/// A line read and checked: `Ok(None)` if it holds no form. A read error
/// and a check error are the same to the REPL.
pub(crate) fn line(env: &Env, line: &str) -> Checked<Option<Step>> {
    read(line)?.map(|form| interpret(env, &form)).transpose()
}

/// Parts a checked line into what the graph builds or what the REPL does:
/// never both, so the effects a command's construct emits never meet these
/// in one instant.
pub(crate) fn split(checked: Checked<Option<Step>>) -> (Option<Rc<Command>>, Option<Effect>) {
    let step = match checked {
        Ok(Some(step)) => step,
        Ok(None) => return (None, None),
        Err(message) => return (None, Some(Effect::Error(message))),
    };
    match step {
        Step::Send(command) => (Some(Rc::new(command)), None),
        Step::Say(lines) => (None, Some(Effect::Say(lines))),
    }
}

/// What a checked line asks for, decided against the [`Env`] alone. The
/// graph runs [`line()`] in a snapshot of `Env`, and [`split`] parts its
/// result into a command for the graph and an [`Effect`] for the REPL.
pub(crate) enum Step {
    /// A command for the graph: every command but `help` and `graph`.
    Send(Command),
    /// Lines to print: `help` and `graph`.
    Say(Vec<String>),
}

/// `(input s Int)`: a new input stream of that type. Or `(input x 0)`: a
/// new input cell, whose type is the literal's.
fn input(env: &Env, name: &Form, start: &Form) -> Checked<Step> {
    let name = fresh(env, name)?.to_string();
    if let Form::Symbol(ty) = start {
        let ty = Type::named(ty).ok_or_else(|| format!("{ty} is not a type or a literal"))?;
        let shown = format!("(input {ty})");
        return Ok(Step::Send(Command::InputStream { name, ty, shown }));
    }
    let literal = literal_of(start)?;
    let shown = format!("(input {literal})");
    Ok(Step::Send(Command::Input {
        name,
        literal,
        shown,
    }))
}

/// `(tick t 1000)`: an `Int` input that a timer sets to 1, 2, 3, ...,
/// one every 1000 ms, starting at 0.
fn tick(env: &Env, name: &Form, period: &Form) -> Checked<Step> {
    let name = fresh(env, name)?.to_string();
    let period = match period {
        Form::Literal(Value::Int(ms)) if *ms > 0 => Duration::from_millis(ms.cast_unsigned()),
        _ => return Err(format!("{period} is not a period in milliseconds")),
    };
    let shown = format!("(tick {})", period.as_millis());
    Ok(Step::Send(Command::Tick {
        name,
        shown,
        period,
    }))
}

/// `(def y (lift (fn [a] (f a)) x))`, `(def c (hold s 0))` or `(def y x)`, of a new name or an
/// existing one.
fn def(env: &Env, name: &Form, definition: &Form) -> Checked<Step> {
    let shown = definition.to_string();
    let bound = match name {
        Form::Symbol(name) => env.binding(name),
        _ => None,
    };
    let Some(binding) = bound else {
        let name = fresh(env, name)?.to_string();
        let (ty, def) = check::definition(env, definition)?;
        let uses = uses(definition);
        return Ok(Step::Send(Command::Define {
            name,
            ty,
            def,
            shown,
            uses,
        }));
    };
    let Kind::Defined(key) = binding.kind else {
        return Err(format!(
            "{name} is an input, and an input cannot be redefined"
        ));
    };
    let (name, ty) = (binding.name.clone(), binding.ty);
    let (new_ty, def) = check::definition(env, definition)?;
    let uses = uses(definition);
    // 3: no cycle, through the definitions the bindings have now.
    if let Some(cycle) = cycle(env, &name, &uses) {
        return Err(format!(
            "(def {name} {shown}) would make a cycle: {}",
            cycle.join(" -> ")
        ));
    }
    // 4: the type stays, since dependents were checked against it.
    if new_ty != ty {
        return Err(format!("{name} is {ty}, and {shown} is {new_ty}"));
    }
    Ok(Step::Send(Command::Redefine {
        name,
        key,
        def,
        shown,
        uses,
    }))
}

/// `(defgraph g [a b] (lift (fn [x y] (f x y)) a b))`: a name for the
/// body, which a call builds afresh with the call's arguments for its
/// parameters. The body names only its parameters, and defgraphs defined
/// before it, with their arities; its types are checked at each call.
fn defgraph(env: &Env, name: &Form, params: &Form, body: &Form) -> Checked<Step> {
    if let Form::Symbol(name) = name
        && env.graphdef(name).is_some()
    {
        return Err(format!(
            "{name} is a defgraph, and a defgraph cannot be redefined: \
             the bindings built from it would not follow"
        ));
    }
    let name = fresh(env, name)?;
    if registry::named(name).next().is_some() {
        return Err(format!("{name} is a function in the registry"));
    }
    let names = params_of(params)?;
    shape(env, name, &names, body)?;
    Ok(Step::Send(Command::Defgraph(Graphdef {
        name: name.to_string(),
        params: names,
        body: body.clone(),
        shown: format!("(defgraph {name} {params} {body})"),
    })))
}

/// `(set x 5)`: a value for an input cell.
fn set(env: &Env, name: &Form, literal: &Form) -> Checked<Step> {
    let (binding, key) = input_of(env, name)?;
    match binding.ty {
        NodeType::Cell(ty) => value_for(binding, key, ty, literal),
        NodeType::Stream(_) => Err(format!(
            "{name} is a stream, and set is for cells: use (send {name} {literal})"
        )),
    }
}

/// `(send s 5)`: an event for an input stream.
fn send(env: &Env, name: &Form, literal: &Form) -> Checked<Step> {
    let (binding, key) = input_of(env, name)?;
    match binding.ty {
        NodeType::Stream(ty) => value_for(binding, key, ty, literal),
        NodeType::Cell(_) => Err(format!(
            "{name} is a cell, and send is for streams: use (set {name} {literal})"
        )),
    }
}

/// The input a form names, and its key.
fn input_of<'e>(env: &'e Env, name: &Form) -> Checked<(&'e Binding, Key)> {
    let binding = lookup(env, name)?;
    match binding.kind {
        Kind::Input(key) => Ok((binding, key)),
        Kind::Tick(_) => Err(format!("{name} is a tick, which its timer sets")),
        Kind::Defined(_) => Err(format!("{name} is not an input")),
    }
}

/// A literal for an input that carries `ty`, routed to it by its key.
fn value_for(input: &Binding, key: Key, ty: Type, literal: &Form) -> Checked<Step> {
    let literal = literal_of(literal)?;
    if literal.ty() != ty {
        return Err(format!(
            "{} is {}, and {literal} is {}",
            input.name,
            input.ty,
            literal.ty()
        ));
    }
    Ok(Step::Send(Command::Set { key, literal }))
}

/// `(watch y)`: prints `y = value` now and at every step of a cell, and at
/// every event of a stream.
fn watch(env: &Env, name: &Form) -> Checked<Step> {
    let binding = lookup(env, name)?;
    if env.watched(&binding.name) {
        return Err(format!("already watching {}", binding.name));
    }
    Ok(Step::Send(Command::Watch {
        name: binding.name.clone(),
        node: binding.node,
    }))
}

/// `(unwatch y)`: stops the printing `(watch y)` started.
fn unwatch(env: &Env, name: &Form) -> Checked<Step> {
    let name = &lookup(env, name)?.name;
    if !env.watched(name) {
        return Err(format!("not watching {name}"));
    }
    Ok(Step::Send(Command::Unwatch(name.clone())))
}

/// `(graph)`: every defgraph, and every binding, its type and its
/// definition.
fn graph(env: &Env) -> Step {
    let graphdefs = env.graphdefs().iter().map(|graph| graph.shown.clone());
    let bindings = env
        .bindings()
        .iter()
        .map(|binding| format!("{} : {} = {}", binding.name, binding.ty, binding.shown));
    Step::Say(graphdefs.chain(bindings).collect())
}
