//! The checks: what a command's forms mean against the namespace and the
//! registry, decided before anything touches the graph. Each is a function
//! of the [`Env`] it checks against, and of nothing else.
//!
//! There are two languages. A graph expression, which `def` binds, is a
//! cell or a stream: a literal, a binding, a `lift`, a `hold`, or a
//! defgraph call. A value expression, a `fn`'s body, computes a value
//! inside a lift: a literal, a parameter, or a registry function's call.
//! Neither reaches into the other, except through a lift's function slot.

use std::collections::HashSet;

use crate::env::{Binding, Env, Graphdef};
use crate::func::{Expr, Func};
use crate::graph::{Def, Initial};
use crate::read::Form;
use crate::registry::{self, Function};
use crate::ty::{Node, NodeType, Type, Value};

pub(crate) type Checked<T> = Result<T, String>;

/// The most cells one lift reads: Portia's tuple `lift` takes six cells,
/// and one of them is the function's.
const MOST_CELLS: usize = 5;

/// What a symbol in an expression names: a binding, at the top, or a
/// parameter, in a `defgraph`'s body, whose argument has the type given.
#[derive(Clone, Copy)]
pub(crate) enum Scope<'a> {
    Top,
    Body(&'a [String], &'a [NodeType]),
}

/// Checks what can be checked of a `defgraph`'s body without its
/// arguments' types: that it names only parameters, defgraphs with the
/// count of arguments each takes, and lifts whose fns pass
/// [`value_shape`].
pub(crate) fn shape(env: &Env, graph: &str, params: &[String], body: &Form) -> Checked<()> {
    match body {
        Form::Literal(_) => Ok(()),
        Form::Symbol(name) if params.contains(name) => Ok(()),
        Form::Symbol(name) => Err(format!(
            "the body of {graph} names {name}, which is not one of its parameters"
        )),
        Form::Vector(_) => Err(format!("{body} is not an expression")),
        Form::List(forms) => {
            let (function, args) = head(body, forms)?;
            let cells = if function == "hold" {
                return Err(HOLD_BINDS.to_string());
            } else if reads(function) {
                return Err(only_initial(function));
            } else if function == "lift" {
                lift(env, args, Some((graph, params)))?.cells
            } else {
                graphdef(env, function, args.len())?;
                args
            };
            cells
                .iter()
                .try_for_each(|cell| shape(env, graph, params, cell))
        }
    }
}

/// Checks what a `def` binds: a hold, which can only be the whole
/// definition, or what [`check`] takes.
pub(crate) fn definition(env: &Env, form: &Form) -> Checked<(NodeType, Def)> {
    let Form::List(forms) = form else {
        return check(env, form, Scope::Top);
    };
    let (function, args) = head(form, forms)?;
    if function != "hold" {
        return check(env, form, Scope::Top);
    }
    let [stream, initial] = args else {
        return Err("hold takes a stream and an initial value".to_string());
    };
    let (ty, def) = check(env, stream, Scope::Top)?;
    let NodeType::Stream(value) = ty else {
        return Err(format!("{stream} is a cell, and a hold takes a stream"));
    };
    let (starts, start) = starts_at(env, initial)?;
    if starts != value {
        return Err(format!("{stream} is {ty}, and {initial} is {starts}"));
    }
    Ok((NodeType::Cell(value), Def::Hold(Box::new(def), start)))
}

/// Checks a hold's initial value: a literal, `(sample c)` or `(default c)`.
/// Any other expression would read as something the hold follows.
fn starts_at(env: &Env, initial: &Form) -> Checked<(Type, Initial)> {
    let not_initial = || {
        format!(
            "{initial} is not an initial value: \
             a hold starts at a literal, (sample cell) or (default hold)"
        )
    };
    let forms = match initial {
        Form::Literal(literal) => return Ok((literal.ty(), Initial::Literal(literal.clone()))),
        Form::List(forms) => forms,
        Form::Symbol(_) | Form::Vector(_) => return Err(not_initial()),
    };
    let Some((Form::Symbol(read), args)) = forms.split_first() else {
        return Err(not_initial());
    };
    if !reads(read) {
        return Err(not_initial());
    }
    let [name @ Form::Symbol(_)] = args else {
        return Err(format!("{read} takes the name of one binding"));
    };
    let binding = lookup(env, name)?;
    let cell = if read == "sample" {
        match binding.node {
            Node::Cell(cell) => cell,
            Node::Stream(_) => {
                return Err(format!("{name} is a stream, and has no value to sample"));
            }
        }
    } else {
        binding
            .initial
            .ok_or_else(|| format!("{name} is not a hold, so it has no initial value"))?
    };
    Ok((binding.ty.carries(), Initial::Sample(cell)))
}

/// Whether a form of this name reads a binding once, for a hold to start
/// at, and doesn't depend on it.
fn reads(form: &str) -> bool {
    form == "sample" || form == "default"
}

/// Why a `sample` or a `default` can't be anywhere else.
fn only_initial(read: &str) -> String {
    format!("{read} reads a value once, so it can only be a hold's initial value")
}

/// Why a hold can't be inside another definition: rebuilding that would
/// reset it, with no name to carry its state by.
const HOLD_BINDS: &str =
    "a hold keeps state, so it has to be a binding of its own: def it, and use its name here";

/// Checks an expression against the namespace and the registry, before
/// anything touches the graph: a literal, a name, a lift, or a defgraph's
/// call. A lift's cells check, and its fn's body checks over their types,
/// for one of the signatures of each function it calls. A defgraph's body
/// checks with the arguments' types for its parameters. Returns the
/// result's type and the definition.
pub(crate) fn check(env: &Env, definition: &Form, scope: Scope) -> Checked<(NodeType, Def)> {
    let forms = match definition {
        Form::Vector(_) => return Err(format!("{definition} is not an expression")),
        Form::Literal(literal) => {
            return Ok((NodeType::Cell(literal.ty()), Def::Literal(literal.clone())));
        }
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
    let (function, args) = head(definition, forms)?;
    if function == "lift" {
        // A defgraph's body passed `shape`, so its lifts can't fail here.
        let lift = lift(env, args, None)?;
        let (types, cells) = check_all(env, lift.cells, scope)?;
        let types = values_of(lift.cells, &types)?;
        let (ty, body) = value(lift.body, &lift.params, &types)?;
        return Ok((NodeType::Cell(ty), Def::Lift(Func::new(body), cells)));
    }
    if function == "hold" {
        return Err(HOLD_BINDS.to_string());
    }
    if reads(function) {
        return Err(only_initial(function));
    }
    let graph = graphdef(env, function, args.len())?;
    let (types, checked) = check_all(env, args, scope)?;
    let (ty, body) = check(env, &graph.body, Scope::Body(&graph.params, &types))
        .map_err(|message| format!("in {definition}: {message}"))?;
    Ok((ty, Def::Call(checked, Box::new(body))))
}

/// The types of the values of a lift's `cells`, whose types are `types`,
/// if each is a cell.
fn values_of(cells: &[Form], types: &[NodeType]) -> Checked<Vec<Type>> {
    cells
        .iter()
        .zip(types)
        .map(|(form, ty)| match ty {
            NodeType::Cell(ty) => Ok(*ty),
            NodeType::Stream(_) => Err(format!("{form} is a stream, and a lift takes only cells")),
        })
        .collect()
}

fn check_all(env: &Env, forms: &[Form], scope: Scope) -> Checked<(Vec<NodeType>, Vec<Def>)> {
    let mut types = Vec::with_capacity(forms.len());
    let mut defs = Vec::with_capacity(forms.len());
    for form in forms {
        let (ty, def) = check(env, form, scope)?;
        types.push(ty);
        defs.push(def);
    }
    Ok((types, defs))
}

/// A list's head, which names what it applies, and its arguments.
fn head<'f>(form: &Form, forms: &'f [Form]) -> Checked<(&'f str, &'f [Form])> {
    match forms.split_first() {
        Some((Form::Symbol(function), args)) => Ok((function, args)),
        _ => Err(format!("{form} does not start with a function's name")),
    }
}

/// The defgraph a graph expression calls, which takes `count` arguments.
fn graphdef<'e>(env: &'e Env, function: &str, count: usize) -> Checked<&'e Graphdef> {
    if function == "fn" {
        return Err(FN_SLOT.to_string());
    }
    if registry::named(function).next().is_some() {
        return Err(format!(
            "{function} is a function of values, and only a lift's fn can call it"
        ));
    }
    let graph = env
        .graphdef(function)
        .ok_or_else(|| format!("no function named {function}"))?;
    let arity = graph.params.len();
    if count != arity {
        return Err(format!("{function} takes {arity} arguments, not {count}"));
    }
    Ok(graph)
}

const FN_SLOT: &str = "a fn can only be a lift's function";

/// The name and parameters of the defgraph whose body is being checked, or
/// `None` outside one.
type Graph<'a> = Option<(&'a str, &'a [String])>;

/// A lift, read: its fn's parameters and body, and the cells it's over.
struct Lift<'f> {
    params: Vec<String>,
    body: &'f Form,
    cells: &'f [Form],
}

/// Reads `(lift (fn [param ...] body) cell ...)` from its arguments, and
/// checks what can be checked without the cells' types: one to
/// [`MOST_CELLS`] of them, a parameter for each, and a body that passes
/// [`value_shape`]. `graph` is the defgraph whose body the lift is in, if
/// it's in one.
fn lift<'f>(env: &Env, args: &'f [Form], graph: Graph) -> Checked<Lift<'f>> {
    let Some((function, cells)) = args.split_first() else {
        return Err("lift takes a fn and at least one cell".to_string());
    };
    if cells.is_empty() {
        return Err("lift takes a fn and at least one cell".to_string());
    }
    if cells.len() > MOST_CELLS {
        return Err(format!(
            "lift takes at most {MOST_CELLS} cells, not {}",
            cells.len()
        ));
    }
    let not_a_fn = || format!("{function} is not a fn: a lift's function is (fn [param ...] expr)");
    let Form::List(forms) = function else {
        return Err(not_a_fn());
    };
    let [Form::Symbol(fn_), params, body] = forms.as_slice() else {
        return Err(not_a_fn());
    };
    if fn_ != "fn" {
        return Err(not_a_fn());
    }
    let params = params_of(params)?;
    if params.len() != cells.len() {
        return Err(format!(
            "the fn takes {} parameters, and the lift passes it {} cells",
            params.len(),
            cells.len()
        ));
    }
    value_shape(env, body, &params, graph)?;
    Ok(Lift {
        params,
        body,
        cells,
    })
}

/// A vector of parameters' names, each one a name, and none twice.
pub(crate) fn params_of(params: &Form) -> Checked<Vec<String>> {
    let Form::Vector(forms) = params else {
        return Err(format!("{params} is not a vector of parameters"));
    };
    let mut names: Vec<String> = Vec::with_capacity(forms.len());
    for form in forms {
        let param = match form {
            Form::Symbol(param) if identifier(param) => param,
            _ => return Err(format!("{form} cannot be a name")),
        };
        if names.contains(param) {
            return Err(format!("{params} names {param} twice"));
        }
        names.push(param.clone());
    }
    Ok(names)
}

/// Checks what can be checked of a fn's body without its parameters'
/// types: that it names only its parameters, and registry functions with
/// the count of arguments each takes. A binding is a cell, and a lift or a
/// defgraph builds cells, so none of them can be in it. `graph` decides
/// what the refusal of a cell says to do: a defgraph's body can't name a
/// binding either, so there it has to come in as an argument.
fn value_shape(env: &Env, body: &Form, params: &[String], graph: Graph) -> Checked<()> {
    match body {
        Form::Literal(_) => Ok(()),
        Form::Symbol(name) if params.contains(name) => Ok(()),
        Form::Symbol(name) if env.binding(name).is_some_and(streams) => Err(format!(
            "{name} is a stream, and a fn sees only its parameters"
        )),
        Form::Symbol(name) if env.binding(name).is_some() => Err(match graph {
            Some((graph, cells)) if !cells.contains(name) => format!(
                "{name} is a cell, and a fn sees only its parameters: \
                 give {graph} a parameter for it, and pass that to the lift"
            ),
            _ => format!(
                "{name} is a cell, and a fn sees only its parameters: pass {name} to the lift"
            ),
        }),
        Form::Symbol(name) => Err(format!("the fn has no parameter named {name}")),
        Form::Vector(_) => Err(format!("{body} is not an expression")),
        Form::List(forms) => {
            let (function, args) = head(body, forms)?;
            let builds = |what: &str| {
                format!("{what}, which builds cells, and a fn's body only computes a value")
            };
            if function == "lift" || function == "hold" {
                return Err(builds(&format!("{function} is a graph form")));
            }
            if function == "fn" {
                return Err(FN_SLOT.to_string());
            }
            if reads(function) {
                return Err(only_initial(function));
            }
            if env.graphdef(function).is_some() {
                return Err(builds(&format!("{function} is a defgraph")));
            }
            let arity = registry::named(function)
                .next()
                .ok_or_else(|| format!("no function named {function}"))?
                .params
                .len();
            // The signatures of one name share an arity.
            if args.len() != arity {
                return Err(format!(
                    "{function} takes {arity} arguments, not {}",
                    args.len()
                ));
            }
            args.iter()
                .try_for_each(|arg| value_shape(env, arg, params, graph))
        }
    }
}

/// Whether a binding is a stream.
fn streams(binding: &Binding) -> bool {
    matches!(binding.ty, NodeType::Stream(_))
}

/// Types a fn's body that passed [`value_shape`], with `types` for its
/// parameters' types, and compiles it.
fn value(body: &Form, params: &[String], types: &[Type]) -> Checked<(Type, Expr)> {
    match body {
        Form::Literal(literal) => Ok((literal.ty(), Expr::Const(literal.clone()))),
        Form::Symbol(name) => match params.iter().position(|p| p == name) {
            Some(i) => Ok((types[i], Expr::Arg(i))),
            None => Err(format!("the fn has no parameter named {name}")),
        },
        Form::Vector(_) => Err(format!("{body} is not an expression")),
        Form::List(forms) => {
            let (function, args) = head(body, forms)?;
            let mut arg_types = Vec::with_capacity(args.len());
            let mut exprs = Vec::with_capacity(args.len());
            for arg in args {
                let (ty, expr) = value(arg, params, types)?;
                arg_types.push(ty);
                exprs.push(expr);
            }
            let f = resolve(function, args, &arg_types)?;
            Ok((f.result, Expr::Apply(f.apply, exprs)))
        }
    }
}

/// The signature of `function` whose parameters are `types`, the types of
/// `args`. Its name is in the registry, with their count for its arity.
fn resolve(function: &str, args: &[Form], types: &[Type]) -> Checked<&'static Function> {
    let candidates: Vec<&Function> = registry::named(function).collect();
    if let Some(f) = candidates.iter().find(|f| f.params == types) {
        return Ok(f);
    }
    Err(if let [f] = candidates.as_slice() {
        #[expect(
            clippy::expect_used,
            reason = "value_shape checked the count, and the one signature didn't match, so an argument differs"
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
            signature(types)
        )
    })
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

pub(crate) fn literal_of(form: &Form) -> Checked<Value> {
    match form {
        Form::Literal(literal) => Ok(literal.clone()),
        _ => Err(format!("{form} is not a literal")),
    }
}

/// The bindings a checked definition depends on, at any depth, for the
/// cycle check: every one it names, except in a `sample` or a `default`.
pub(crate) fn uses(definition: &Form) -> Vec<String> {
    let mut names = Vec::new();
    named(definition, &mut names);
    names
}

fn named(form: &Form, names: &mut Vec<String>) {
    match form {
        Form::Symbol(name) => names.push(name.clone()),
        // A fn's body names only its parameters.
        Form::List(forms) if matches!(forms.first(), Some(Form::Symbol(head)) if head == "fn") => {}
        // A sample or a default reads its binding once, when it's built.
        Form::List(forms) if matches!(forms.first(), Some(Form::Symbol(head)) if reads(head)) => {}
        // The head of a checked list is a function's name, not a binding's.
        Form::List(forms) => forms.iter().skip(1).for_each(|form| named(form, names)),
        Form::Literal(_) | Form::Vector(_) => {}
    }
}
