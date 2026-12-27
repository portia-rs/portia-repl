//! What a line means: read, then each command a function of the [`Env`] it
//! checks against, returning the [`Step`] it asks for. Nothing here touches
//! the graph, the clock or the output: the graph runs it in a snapshot of
//! `Env`, and [`Repl::perform`](crate::Repl::perform) does the effects.

use std::rc::Rc;
use std::time::Duration;

use crate::check::{
    self, Checked, arrow, cycle, fresh, literal_of, lookup, params_of, shape, uses,
};
use crate::env::{Env, Graphdef, Kind, Redefn};
use crate::graph::{Command, Effect, NewDefn};
use crate::read::{Form, read};
use crate::registry;
use crate::ty::{Type, Value};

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

/// `(input s Int)`: a new input stream of that type.
fn input(env: &Env, name: &Form, ty: &Form) -> Checked<Step> {
    let name = fresh(env, name)?.to_string();
    let named = match ty {
        Form::Symbol(ty) => Type::named(ty),
        _ => None,
    };
    let ty = named
        .ok_or_else(|| format!("{ty} is not a type: an input is a stream of Int, Bool or Str"))?;
    let shown = format!("(input {ty})");
    Ok(Step::Send(Command::Input { name, ty, shown }))
}

/// `(tick t 1000)`: an `Int` stream that a timer sends 1, 2, 3, ... to,
/// one every 1000 ms.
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
        let (ty, def) = check::definition(env, definition, Some(&name))?;
        let uses = uses(env, definition);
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
    let (new_ty, def) = check::definition(env, definition, None)?;
    let uses = uses(env, definition);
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

/// `(defn f [x] (add x 1))`: a name for a function of values, which a
/// `fn` or another `defn` can call. Of an existing `defn`, a new function,
/// which its callers follow.
fn defn(env: &Env, name: &Form, params: &Form, body: &Form) -> Checked<Step> {
    let shown = format!("{params} {body}");
    let bound = match name {
        Form::Symbol(name) => env.defn(name),
        _ => None,
    };
    if let Some(defn) = bound {
        let signed = check::defn(env, &defn.name, Some(defn), params, body)?;
        // The type stays, since callers were checked against it.
        if (&signed.types, signed.result) != (&defn.types, defn.result) {
            return Err(format!(
                "{name} is {}, and {body} makes it {}",
                arrow(&defn.types, defn.result),
                arrow(&signed.types, signed.result)
            ));
        }
        return Ok(Step::Send(Command::Redefn {
            key: defn.key,
            lambda: signed.lambda,
            change: Redefn {
                name: defn.name.clone(),
                params: signed.params,
                shown,
                uses: signed.uses,
            },
        }));
    }
    let name = fresh(env, name)?;
    if registry::named(name).next().is_some() {
        return Err(format!("{name} is a function in the registry"));
    }
    let signed = check::defn(env, name, None, params, body)?;
    Ok(Step::Send(Command::Defn(NewDefn {
        name: name.to_string(),
        params: signed.params,
        types: signed.types,
        result: signed.result,
        lambda: signed.lambda,
        shown,
        uses: signed.uses,
    })))
}

/// `(send s 5)`: an event for an input stream, routed to it by its key.
fn send(env: &Env, name: &Form, literal: &Form) -> Checked<Step> {
    let binding = lookup(env, name)?;
    let name = &binding.name;
    let key = match binding.kind {
        Kind::Input(key) => key,
        Kind::Tick(_) => return Err(format!("{name} is a tick, and only its timer sends to it")),
        Kind::Defined(_) => return Err(format!("{name} is not an input")),
    };
    let ty = binding.ty;
    let literal = literal_of(literal)?;
    if literal.ty() != ty.carries() {
        return Err(format!("{name} is {ty}, and {literal} is {}", literal.ty()));
    }
    Ok(Step::Send(Command::Send { key, literal }))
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

/// `(graph)`: every defgraph, then every defn and every binding, with its
/// type and its definition.
fn graph(env: &Env) -> Step {
    let graphdefs = env.graphdefs().iter().map(|graph| graph.shown.clone());
    let defns = env.defns().iter().map(|defn| {
        let types = arrow(&defn.types, defn.result);
        format!("{} : {types} = (defn {})", defn.name, defn.shown)
    });
    let bindings = env
        .bindings()
        .iter()
        .map(|binding| format!("{} : {} = {}", binding.name, binding.ty, binding.shown));
    Step::Say(graphdefs.chain(defns).chain(bindings).collect())
}
