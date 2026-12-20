//! The checks: what a command's forms mean against the namespace and the
//! registry, decided before anything touches the graph. Each is a function
//! of the [`Env`] it checks against, and of nothing else.

use std::collections::HashSet;

use crate::env::{Binding, Env};
use crate::graph::Def;
use crate::read::Form;
use crate::registry::{self, Function};
use crate::ty::{Literal, Type};

pub(crate) type Checked<T> = Result<T, String>;

/// What a symbol in an expression names: a binding, at the top, or a
/// parameter, in a `defgraph`'s body, whose argument has the type given.
#[derive(Clone, Copy)]
pub(crate) enum Scope<'a> {
    Top,
    Body(&'a [String], &'a [Type]),
}

/// Checks what can be checked of a `defgraph`'s body without its
/// arguments' types: that it names only parameters, and functions that
/// exist with the count of arguments each takes.
pub(crate) fn shape(env: &Env, graph: &str, params: &[String], body: &Form) -> Checked<()> {
    match body {
        Form::Literal(_) => Ok(()),
        Form::Symbol(name) if params.contains(name) => Ok(()),
        Form::Symbol(name) => Err(format!(
            "the body of {graph} names {name}, which is not one of its parameters"
        )),
        Form::Vector(_) => Err(format!("{body} is not an expression")),
        Form::List(forms) => {
            let Some((Form::Symbol(function), args)) = forms.split_first() else {
                return Err(format!("{body} does not start with a function's name"));
            };
            arity_of(env, function, args.len())?;
            args.iter()
                .try_for_each(|arg| shape(env, graph, params, arg))
        }
    }
}

/// Checks a definition against the namespace and the registry, before
/// anything touches the graph: a literal, a name, or an application, of
/// which (1) the function exists and the count of arguments is its
/// arity, and (2) each argument checks, and its type is the one the
/// signature names, for one of the signatures its name has; or, for a
/// defgraph, the body checks with the arguments' types for its
/// parameters. Returns the result's type and the definition.
pub(crate) fn check(env: &Env, definition: &Form, scope: Scope) -> Checked<(Type, Def)> {
    let forms = match definition {
        Form::Vector(_) => return Err(format!("{definition} is not an expression")),
        Form::Literal(literal) => return Ok((literal.ty(), Def::Literal(literal.clone()))),
        Form::Symbol(name) => {
            return match scope {
                Scope::Top => {
                    let binding = lookup(env, definition)?;
                    Ok((binding.ty, Def::Binding(binding.node)))
                }
                Scope::Body(params, types) => match params.iter().position(|p| p == name) {
                    Some(i) => Ok((types[i], Def::Param(i))),
                    None => Err(format!("no parameter named {name}")),
                },
            };
        }
        Form::List(forms) => forms,
    };
    let Some((Form::Symbol(function), args)) = forms.split_first() else {
        return Err(format!(
            "{definition} does not start with a function's name"
        ));
    };
    arity_of(env, function, args.len())?;
    let mut types = Vec::with_capacity(args.len());
    let mut checked = Vec::with_capacity(args.len());
    for form in args {
        let (ty, arg) = check(env, form, scope)?;
        types.push(ty);
        checked.push(arg);
    }
    if let Some(graph) = env.graphdef(function) {
        let (ty, body) = check(env, &graph.body, Scope::Body(&graph.params, &types))
            .map_err(|message| format!("in {definition}: {message}"))?;
        return Ok((ty, Def::Call(checked, Box::new(body))));
    }
    let candidates: Vec<&Function> = registry::named(function).collect();
    if let Some(f) = candidates.iter().find(|f| f.params == types) {
        return Ok((f.result, Def::Apply(f.wire, checked)));
    }
    Err(if let [f] = candidates.as_slice() {
        #[expect(
            clippy::expect_used,
            reason = "arity_of checked the count, and the one signature didn't match, so an argument differs"
        )]
        let i = (0..types.len())
            .find(|&i| f.params[i] != types[i])
            .expect("an argument of another type");
        format!(
            "{function} takes {} as argument {}, and {} is {}",
            f.params[i],
            i + 1,
            args[i],
            types[i]
        )
    } else {
        let takes: Vec<String> = candidates.iter().map(|f| signature(f.params)).collect();
        let args: Vec<String> = args.iter().map(Form::to_string).collect();
        format!(
            "{function} takes {}, and {} is {}",
            takes.join(" or "),
            args.join(" "),
            signature(&types)
        )
    })
}

/// Checks that `function` is in the registry or a defgraph, and takes
/// `count` arguments.
fn arity_of(env: &Env, function: &str, count: usize) -> Checked<()> {
    // The signatures of one name share an arity.
    let arity = match registry::named(function).next() {
        Some(f) => f.params.len(),
        None => match env.graphdef(function) {
            Some(graph) => graph.params.len(),
            None => return Err(format!("no function named {function}")),
        },
    };
    if count != arity {
        return Err(format!("{function} takes {arity} arguments, not {count}"));
    }
    Ok(())
}

/// The path from `name` back to itself, if a definition naming `uses`
/// would close one.
pub(crate) fn cycle(env: &Env, name: &str, uses: &[String]) -> Option<Vec<String>> {
    let mut path = vec![name.to_string()];
    let mut seen = HashSet::new();
    reaches(env, uses, name, &mut path, &mut seen).then_some(path)
}

fn reaches(
    env: &Env,
    from: &[String],
    target: &str,
    path: &mut Vec<String>,
    seen: &mut HashSet<String>,
) -> bool {
    for next in from {
        path.push(next.clone());
        if next == target {
            return true;
        }
        if seen.insert(next.clone()) {
            #[expect(
                clippy::expect_used,
                reason = "a binding's uses were bindings when it was checked, and nothing drops one from Env yet"
            )]
            let uses = &env
                .binding(next)
                .expect("a binding uses only bindings")
                .uses;
            if reaches(env, uses, target, path, seen) {
                return true;
            }
        }
        path.pop();
    }
    false
}

/// The binding a form names.
pub(crate) fn lookup<'e>(env: &'e Env, name: &Form) -> Checked<&'e Binding> {
    let found = match name {
        Form::Symbol(name) => env.binding(name),
        _ => None,
    };
    found.ok_or_else(|| format!("no binding named {name}"))
}

/// Checks that a form can name a new binding, and returns the name.
pub(crate) fn fresh<'f>(env: &Env, name: &'f Form) -> Checked<&'f str> {
    let Form::Symbol(name) = name else {
        return Err(format!("{name} cannot be a name"));
    };
    if !identifier(name) {
        return Err(format!("{name} cannot be a name"));
    }
    if let Some(what) = crate::interpret::reserved(name) {
        return Err(format!("{name} is {what}, and cannot be a name"));
    }
    if env.binding(name).is_some() {
        return Err(format!("{name} is already bound"));
    }
    if env.graphdef(name).is_some() {
        return Err(format!("{name} is a defgraph"));
    }
    Ok(name)
}

/// A signature's parameter types, as `(Bool, Int, Int)`.
pub(crate) fn signature(types: &[Type]) -> String {
    let types: Vec<String> = types.iter().map(Type::to_string).collect();
    format!("({})", types.join(", "))
}

/// Whether a symbol can name a binding, a defgraph or a parameter.
pub(crate) fn identifier(name: &str) -> bool {
    let mut chars = name.chars();
    chars
        .next()
        .is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
        && chars.all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
}

pub(crate) fn literal_of(form: &Form) -> Checked<Literal> {
    match form {
        Form::Literal(literal) => Ok(literal.clone()),
        _ => Err(format!("{form} is not a literal")),
    }
}

/// The bindings a checked definition names, at any depth, for the cycle
/// check.
pub(crate) fn uses(definition: &Form) -> Vec<String> {
    let mut names = Vec::new();
    named(definition, &mut names);
    names
}

fn named(form: &Form, names: &mut Vec<String>) {
    match form {
        Form::Symbol(name) => names.push(name.clone()),
        // The head of a checked list is a function's name, not a binding's.
        Form::List(forms) => forms.iter().skip(1).for_each(|form| named(form, names)),
        Form::Literal(_) | Form::Vector(_) => {}
    }
}
