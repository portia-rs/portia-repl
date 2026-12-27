//! The checks: what a command's forms mean against the namespace and the
//! registry, decided before anything touches the graph. Each is a function
//! of the [`Env`] it checks against, and of nothing else.
//!
//! There are two languages. A graph expression, which `def` binds, is a
//! cell or a stream: a literal, a binding, a combinator (`lift`, `map`,
//! `snapshot`, `filter` or `merge`), a `hold`, or a defgraph call. A value
//! expression, a `fn`'s or a `defn`'s body, computes a value inside a node:
//! a literal, a parameter, or a call of a registry function or a defn.
//! Neither reaches into the other, except through a combinator's function
//! slot.

use std::collections::HashSet;

use crate::env::{Binding, Defn, Env, Graphdef};
use crate::func::{Expr, Func};
use crate::graph::{Callable, Def, Initial, Lambda};
use crate::infer::infer;
use crate::read::Form;
use crate::registry::{self, Function};
use crate::ty::{Node, NodeType, Type, Value};

pub(crate) type Checked<T> = Result<T, String>;

/// The most cells one combinator reads. It's `lift`'s limit: Portia's tuple
/// `lift` takes six cells, and one of them is the function's.
const MOST_CELLS: usize = 5;

/// What a symbol in an expression names: a binding, at the top, or a
/// parameter, in a `defgraph`'s body, whose argument has the type given. In
/// a hold that's a new binding's definition, the binding's own name is one
/// too, of the type given: it stands for a cell that isn't built yet.
#[derive(Clone, Copy)]
pub(crate) enum Scope<'a> {
    Top,
    Defining(&'a str, NodeType),
    Body(&'a [String], &'a [NodeType]),
}

/// Checks what can be checked of a `defgraph`'s body without its
/// arguments' types: that it names only parameters, defgraphs with the
/// count of arguments each takes, and combinators whose fns pass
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
            let args = if function == "hold" {
                return Err(HOLD_BINDS.to_string());
            } else if reads(function) {
                return Err(only_initial(function));
            } else if let Some(combinator) = Combinator::named(function) {
                applied(env, combinator, args, Place::Defgraph(graph, params))?.args
            } else {
                graphdef(env, function, args.len())?;
                args
            };
            args.iter()
                .try_for_each(|arg| shape(env, graph, params, arg))
        }
    }
}

/// Checks what a `def` binds: a hold, which can only be the whole
/// definition, or what [`check`] takes. `new` is the name, if it isn't bound
/// yet. A hold can read itself, through a snapshot or a filter, and its
/// initial value gives the type to check that by. Nothing else in it can
/// name a cell, so a new hold can't be a cycle.
pub(crate) fn definition(env: &Env, form: &Form, new: Option<&str>) -> Checked<(NodeType, Def)> {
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
    let (starts, start) = starts_at(env, initial)?;
    let scope = new.map_or(Scope::Top, |name| {
        Scope::Defining(name, NodeType::Cell(starts))
    });
    let (ty, def) = check(env, stream, scope)?;
    let NodeType::Stream(value) = ty else {
        return Err(format!("{stream} is a cell, and a hold takes a stream"));
    };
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
/// anything touches the graph: a literal, a name, a combinator, or a
/// defgraph's call. A combinator's arguments check, and its fn's body checks
/// over the types of their values, for one of the signatures of each
/// function it calls. A defgraph's body checks with the arguments' types for
/// its parameters. Returns the result's type and the definition.
pub(crate) fn check(env: &Env, definition: &Form, scope: Scope) -> Checked<(NodeType, Def)> {
    let forms = match definition {
        Form::Vector(_) => return Err(format!("{definition} is not an expression")),
        Form::Literal(literal) => {
            return Ok((NodeType::Cell(literal.ty()), Def::Literal(literal.clone())));
        }
        Form::Symbol(name) => {
            return match scope {
                // The one parameter of a definition that's outside any call.
                Scope::Defining(itself, ty) if itself == name => Ok((ty, Def::Param(0))),
                Scope::Top | Scope::Defining(..) => {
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
    if let Some(combinator) = Combinator::named(function) {
        // A defgraph's body passed `shape`, so its fns can't fail here.
        let new = match scope {
            Scope::Defining(name, _) => Some(name),
            Scope::Top | Scope::Body(..) => None,
        };
        let Applied { function, args } = applied(env, combinator, args, Place::Def(new))?;
        let (types, mut defs) = check_all(env, args, scope)?;
        let types = values_of(combinator, args, &types)?;
        let (ty, func) = function.check(env, args, &types)?;
        let gives = |wanted: Type| {
            if ty == wanted {
                return Ok(());
            }
            let name = combinator.name();
            Err(format!(
                "{}, and this {name}'s function has to give {wanted}",
                function.gives(ty)
            ))
        };
        // What follows the streams is the cells.
        let cells = defs.split_off(combinator.streams());
        let mut streams = defs.into_iter();
        return Ok(match (combinator, streams.next(), streams.next()) {
            (Combinator::Filter, Some(stream), _) => {
                gives(Type::Bool)?;
                let def = Def::Filter(func, Box::new(stream), cells);
                (NodeType::Stream(types[0]), def)
            }
            (_, Some(left), Some(right)) => {
                if types[0] != types[1] {
                    return Err(format!(
                        "a merge's streams carry one type, and {} is {}, and {} is {}",
                        args[0],
                        NodeType::Stream(types[0]),
                        args[1],
                        NodeType::Stream(types[1])
                    ));
                }
                gives(types[0])?;
                let def = Def::Merge(func, Box::new(left), Box::new(right));
                (NodeType::Stream(ty), def)
            }
            (_, Some(stream), None) => {
                let def = Def::Snapshot(func, Box::new(stream), cells);
                (NodeType::Stream(ty), def)
            }
            (_, None, _) => (NodeType::Cell(ty), Def::Lift(func, cells)),
        });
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

/// The types of the values `combinator` passes its fn from `args`, whose
/// types are `types`, if each is what it takes there: its streams, and then
/// cells.
fn values_of(combinator: Combinator, args: &[Form], types: &[NodeType]) -> Checked<Vec<Type>> {
    let name = combinator.name();
    let streams = combinator.streams();
    args.iter()
        .zip(types)
        .enumerate()
        .map(|(i, (form, ty))| match ty {
            NodeType::Stream(ty) if i < streams => Ok(*ty),
            NodeType::Cell(ty) if i >= streams => Ok(*ty),
            NodeType::Cell(_) if streams == 2 => {
                Err(format!("{form} is a cell, and a {name} takes two streams"))
            }
            NodeType::Cell(_) => Err(format!("{form} is a cell, and a {name} takes a stream")),
            NodeType::Stream(_) if streams == 0 => {
                Err(format!("{form} is a stream, and a {name} takes only cells"))
            }
            NodeType::Stream(_) => Err(format!(
                "{form} is a stream, and a {name} takes only cells after its stream"
            )),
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
    if registry::named(function).next().is_some() || env.defn(function).is_some() {
        return Err(format!(
            "{function} is a function of values, and only a fn can call it"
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

const FN_SLOT: &str = "a fn can only be the function of a lift, map, snapshot, filter or merge";

/// What a combinator is part of, which decides what the refusal of a cell in
/// its fn says.
#[derive(Clone, Copy)]
enum Place<'a> {
    /// A binding's definition. The name is a new hold's, which stands for a
    /// cell in it before it's bound.
    Def(Option<&'a str>),
    /// The body of the defgraph with this name and these parameters.
    Defgraph(&'a str, &'a [String]),
}

/// A form that applies a fn, in its first slot, to graph expressions.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Combinator {
    /// A fn of cells' values: a cell.
    Lift,
    /// A fn of a stream's events: a stream.
    Map,
    /// A fn of a stream's events and cells' values: a stream.
    Snapshot,
    /// A fn that says which of a stream's events to keep, from each and
    /// cells' values: a stream.
    Filter,
    /// A fn that makes one event of two streams' simultaneous ones: a
    /// stream of both.
    Merge,
}

impl Combinator {
    fn named(name: &str) -> Option<Combinator> {
        match name {
            "lift" => Some(Combinator::Lift),
            "map" => Some(Combinator::Map),
            "snapshot" => Some(Combinator::Snapshot),
            "filter" => Some(Combinator::Filter),
            "merge" => Some(Combinator::Merge),
            _ => None,
        }
    }

    fn name(self) -> &'static str {
        match self {
            Combinator::Lift => "lift",
            Combinator::Map => "map",
            Combinator::Snapshot => "snapshot",
            Combinator::Filter => "filter",
            Combinator::Merge => "merge",
        }
    }

    /// What it takes, for a refusal of too few arguments or too many.
    fn takes(self) -> &'static str {
        match self {
            Combinator::Lift => "lift takes a fn and at least one cell",
            Combinator::Map => "map takes a fn and a stream",
            Combinator::Snapshot => "snapshot takes a fn, a stream and at least one cell",
            Combinator::Filter => "filter takes a fn, a stream and any cells its fn reads",
            Combinator::Merge => "merge takes a fn and two streams",
        }
    }

    /// How many streams it takes, before any cells.
    fn streams(self) -> usize {
        match self {
            Combinator::Lift => 0,
            Combinator::Map | Combinator::Snapshot | Combinator::Filter => 1,
            Combinator::Merge => 2,
        }
    }

    /// Whether it takes this many cells, short of [`MOST_CELLS`].
    fn takes_cells(self, cells: usize) -> bool {
        match self {
            Combinator::Lift | Combinator::Snapshot => cells > 0,
            Combinator::Map | Combinator::Merge => cells == 0,
            Combinator::Filter => true,
        }
    }

    /// What it passes its fn, given how many cells it has.
    fn passes(self, cells: usize) -> String {
        match (self.streams(), cells) {
            (0, cells) => counted(cells, "cell"),
            (events, 0) => counted(events, "event"),
            (events, cells) => {
                format!(
                    "{} and {}",
                    counted(events, "event"),
                    counted(cells, "cell")
                )
            }
        }
    }
}

/// A count of things, as `1 cell` or `2 cells`.
fn counted(n: usize, thing: &str) -> String {
    let s = if n == 1 { "" } else { "s" };
    format!("{n} {thing}{s}")
}

/// A combinator's arguments, read: its function, and the graph expressions
/// it's applied to.
struct Applied<'f> {
    function: Slotted<'f>,
    args: &'f [Form],
}

/// What a combinator's function slot has in it.
enum Slotted<'f> {
    /// A fn: its parameters and body.
    Fn(Vec<String>, &'f Form),
    /// The name of a registry function or a defn.
    Named(&'f str),
}

impl Slotted<'_> {
    /// Checks the function against `types`, those of the values of `args`
    /// that it's passed, and returns its result's type and what to build.
    fn check(&self, env: &Env, args: &[Form], types: &[Type]) -> Checked<(Type, Callable)> {
        let name = match self {
            Slotted::Fn(params, body) => {
                let (ty, lambda, _) = lambda(env, body, params, types)?;
                return Ok((ty, Callable::Lambda(lambda)));
            }
            Slotted::Named(name) => name,
        };
        if let Some(defn) = env.defn(name) {
            takes(name, &defn.types, args, types)?;
            return Ok((defn.result, Callable::Defn(defn.func)));
        }
        let f = resolve(name, args, types)?;
        let args = (0..types.len()).map(Expr::Arg).collect();
        let lambda = Lambda {
            func: Func::new(Expr::Apply(f.apply, args)),
            callees: Vec::new(),
        };
        Ok((f.result, Callable::Lambda(lambda)))
    }

    /// What a refusal of its result's type says it is.
    fn gives(&self, ty: Type) -> String {
        match self {
            Slotted::Fn(_, body) => format!("{body} is {ty}"),
            Slotted::Named(name) => format!("{name} gives {ty}"),
        }
    }
}

/// Reads `((fn [param ...] body) arg ...)` or `(name arg ...)`, the
/// arguments of `combinator`, and checks what can be checked without their
/// types: that it takes that many, with at most [`MOST_CELLS`] cells, that
/// the function has a parameter for each, and that a fn's body passes
/// [`value_shape`].
fn applied<'f>(
    env: &Env,
    combinator: Combinator,
    args: &'f [Form],
    place: Place,
) -> Checked<Applied<'f>> {
    let name = combinator.name();
    let takes = || combinator.takes().to_string();
    let (function, args) = args.split_first().ok_or_else(takes)?;
    let cells = args
        .len()
        .checked_sub(combinator.streams())
        .filter(|&cells| combinator.takes_cells(cells))
        .ok_or_else(takes)?;
    if cells > MOST_CELLS {
        return Err(format!(
            "{name} takes at most {MOST_CELLS} cells, not {cells}"
        ));
    }
    let counts = |function: &str, params: usize| {
        if params == args.len() {
            return Ok(());
        }
        Err(format!(
            "{function} takes {}, and the {name} passes it {}",
            counted(params, "parameter"),
            combinator.passes(cells)
        ))
    };
    let function = match function {
        Form::Symbol(function) => {
            counts(function, named_function(env, combinator, function)?)?;
            Slotted::Named(function)
        }
        Form::List(forms) if matches!(forms.as_slice(), [Form::Symbol(head), _, _] if head == "fn") =>
        {
            let (params, body) = (params_of(&forms[1])?, &forms[2]);
            counts("the fn", params.len())?;
            value_shape(env, body, &params, Slot::Fn { combinator, place })?;
            Slotted::Fn(params, body)
        }
        _ => {
            return Err(format!(
                "{function} is not a function: {}",
                slot_takes(name)
            ));
        }
    };
    Ok(Applied { function, args })
}

/// What a function slot takes, for a refusal of what's in it.
fn slot_takes(combinator: &str) -> String {
    format!("a {combinator} takes (fn [param ...] expr), or the name of a function")
}

/// How many parameters the function called `name` has, for `combinator`'s
/// function slot. A registry function's signatures share an arity.
fn named_function(env: &Env, combinator: Combinator, name: &str) -> Checked<usize> {
    if let Some(f) = registry::named(name).next() {
        return Ok(f.params.len());
    }
    if let Some(defn) = env.defn(name) {
        return Ok(defn.types.len());
    }
    let what = if let Some(binding) = env.binding(name) {
        match binding.ty {
            NodeType::Cell(_) => "a cell",
            NodeType::Stream(_) => "a stream",
        }
    } else if env.graphdef(name).is_some() {
        "a defgraph"
    } else {
        return Err(format!("no function named {name}"));
    };
    Err(format!(
        "{name} is {what}: {}",
        slot_takes(combinator.name())
    ))
}

/// Whose function a body is, which decides what the refusal of a name in it
/// says.
#[derive(Clone, Copy)]
enum Slot<'a> {
    /// A fn, in a combinator that may be in a defgraph.
    Fn {
        combinator: Combinator,
        place: Place<'a>,
    },
    /// The defn of this name.
    Defn(&'a str),
}

impl Slot<'_> {
    /// What to call the function.
    fn function(self) -> String {
        match self {
            Slot::Fn { .. } => "the fn".to_string(),
            Slot::Defn(name) => name.to_string(),
        }
    }

    /// Whether `name` is the new hold this is in, which is a cell here.
    fn is_in(self, name: &str) -> bool {
        matches!(self, Slot::Fn { place: Place::Def(Some(new)), .. } if new == name)
    }

    /// Why the body can't name the cell `name`, and what to do.
    fn refuses(self, name: &str) -> String {
        let (combinator, place) = match self {
            Slot::Fn { combinator, place } => (combinator, place),
            Slot::Defn(function) => {
                return format!(
                    "{name} is a cell, and a defn sees only its parameters: \
                     give {function} a parameter for its value"
                );
            }
        };
        // A map or a merge takes no cells, and a snapshot does.
        let to = match combinator {
            Combinator::Lift => "the lift",
            Combinator::Map | Combinator::Merge => "a snapshot",
            Combinator::Snapshot => "the snapshot",
            Combinator::Filter => "the filter",
        };
        match place {
            // A defgraph's body can't name a binding either.
            Place::Defgraph(graph, cells) if !cells.iter().any(|cell| cell == name) => format!(
                "{name} is a cell, and a fn sees only its parameters: \
                 give {graph} a parameter for it, and pass that to {to}"
            ),
            _ => {
                format!("{name} is a cell, and a fn sees only its parameters: pass {name} to {to}")
            }
        }
    }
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
/// the count of arguments each takes. A binding is a cell or a stream, and
/// a graph form or a defgraph builds them, so none of them can be in it.
fn value_shape(env: &Env, body: &Form, params: &[String], slot: Slot) -> Checked<()> {
    match body {
        Form::Literal(_) => Ok(()),
        Form::Symbol(name) if params.contains(name) => Ok(()),
        Form::Symbol(name) if env.binding(name).is_some_and(streams) => Err(format!(
            "{name} is a stream, and {} sees only its parameters",
            match slot {
                Slot::Fn { .. } => "a fn",
                Slot::Defn(_) => "a defn",
            }
        )),
        Form::Symbol(name) if env.binding(name).is_some() || slot.is_in(name) => {
            Err(slot.refuses(name))
        }
        Form::Symbol(name) => Err(format!("{} has no parameter named {name}", slot.function())),
        Form::Vector(_) => Err(format!("{body} is not an expression")),
        Form::List(forms) => {
            let (function, args) = head(body, forms)?;
            let builds = |what: &str| {
                format!("{what}, which builds nodes, and a function's body only computes a value")
            };
            if function == "hold" || Combinator::named(function).is_some() {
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
            if let Slot::Defn(name) = slot
                && name == function
            {
                return Err(calls_itself(name, &[name.to_string(), name.to_string()]));
            }
            let arity = registry::named(function)
                .next()
                .map(|f| f.params.len())
                .or_else(|| Some(env.defn(function)?.types.len()))
                .ok_or_else(|| format!("no function named {function}"))?;
            // The signatures of one name share an arity.
            if args.len() != arity {
                return Err(format!(
                    "{function} takes {arity} arguments, not {}",
                    args.len()
                ));
            }
            args.iter()
                .try_for_each(|arg| value_shape(env, arg, params, slot))
        }
    }
}

/// Whether a binding is a stream.
fn streams(binding: &Binding) -> bool {
    matches!(binding.ty, NodeType::Stream(_))
}

/// Types a function's body that passed [`value_shape`], with `types` for
/// its parameters' types, and compiles it. Returns its result's type, the
/// function, and the defns it calls.
fn lambda<'a>(
    env: &'a Env,
    body: &Form,
    params: &'a [String],
    types: &'a [Type],
) -> Checked<(Type, Lambda, Vec<&'a Defn>)> {
    let mut compiler = Compiler {
        env,
        params,
        types,
        callees: Vec::new(),
    };
    let (ty, expr) = compiler.value(body)?;
    let callees = compiler.callees.iter().map(|defn| defn.func).collect();
    let func = Func::new(expr);
    Ok((ty, Lambda { func, callees }, compiler.callees))
}

/// What a function's body is compiled against, and the defns it has called
/// so far, each once.
struct Compiler<'a> {
    env: &'a Env,
    params: &'a [String],
    types: &'a [Type],
    callees: Vec<&'a Defn>,
}

impl Compiler<'_> {
    fn value(&mut self, body: &Form) -> Checked<(Type, Expr)> {
        match body {
            Form::Literal(literal) => Ok((literal.ty(), Expr::Const(literal.clone()))),
            Form::Symbol(name) => match self.params.iter().position(|p| p == name) {
                Some(i) => Ok((self.types[i], Expr::Arg(i))),
                None => Err(format!("no parameter named {name}")),
            },
            Form::Vector(_) => Err(format!("{body} is not an expression")),
            Form::List(forms) => {
                let (function, args) = head(body, forms)?;
                let mut types = Vec::with_capacity(args.len());
                let mut exprs = Vec::with_capacity(args.len());
                for arg in args {
                    let (ty, expr) = self.value(arg)?;
                    types.push(ty);
                    exprs.push(expr);
                }
                let Some(defn) = self.env.defn(function) else {
                    let f = resolve(function, args, &types)?;
                    return Ok((f.result, Expr::Apply(f.apply, exprs)));
                };
                takes(function, &defn.types, args, &types)?;
                let known = self
                    .callees
                    .iter()
                    .position(|known| known.name == defn.name);
                let i = known.unwrap_or_else(|| {
                    self.callees.push(defn);
                    self.callees.len() - 1
                });
                Ok((defn.result, Expr::Call(i, exprs)))
            }
        }
    }
}

/// Checks the types of `args` against the one signature `function` has. The
/// shape has counted them.
fn takes(function: &str, params: &[Type], args: &[Form], types: &[Type]) -> Checked<()> {
    let differs = params.iter().zip(types).position(|(param, ty)| param != ty);
    differs.map_or(Ok(()), |i| {
        Err(format!(
            "{function} takes {} as argument {}, and {} is {}",
            params[i],
            i + 1,
            args[i],
            types[i]
        ))
    })
}

/// The signature of `function` whose parameters are `types`, the types of
/// `args`. Its name is in the registry, with their count for its arity.
fn resolve(function: &str, args: &[Form], types: &[Type]) -> Checked<&'static Function> {
    let candidates: Vec<&Function> = registry::named(function).collect();
    if let [f] = candidates.as_slice() {
        return takes(function, f.params, args, types).map(|()| *f);
    }
    if let Some(f) = candidates.iter().find(|f| f.params == types) {
        return Ok(f);
    }
    let takes: Vec<String> = candidates.iter().map(|f| signature(f.params)).collect();
    let args: Vec<String> = args.iter().map(Form::to_string).collect();
    Err(format!(
        "{function} takes {}, and {} is {}",
        takes.join(" or "),
        args.join(" "),
        signature(types)
    ))
}

/// A `defn` checked: its parameters, their types, its result's, and its
/// function.
pub(crate) struct Signed {
    pub params: Vec<String>,
    pub types: Vec<Type>,
    pub result: Type,
    pub lambda: Lambda,
    /// The names of the defns it calls.
    pub uses: Vec<String>,
}

/// Checks a `defn`'s parameters, `[x (y Int) ...]`, and its body, as a fn's
/// is checked, and that no call in it leads back to it. A cycle of functions'
/// cells would be one no order can evaluate, like a cycle of bindings.
///
/// `old` is the defn this redefines, if there is one. If something calls
/// that, it was checked against its type, so the type has to stay. If
/// nothing does, the type is the new body's to decide, and a parameter that
/// leaves open has the type it had.
pub(crate) fn defn(
    env: &Env,
    name: &str,
    old: Option<&Defn>,
    params: &Form,
    body: &Form,
) -> Checked<Signed> {
    let (params, mut known) = params_and_types(params)?;
    let old_types = old.map_or(&[][..], |old| &old.types);
    let called = old.and_then(|old| Some((old, env.caller(name)?)));
    if let Some((_, caller)) = called {
        if params.len() != old_types.len() {
            return Err(format!(
                "{name} takes {}, and {caller} calls it, so a redefinition can't make that {}",
                counted(old_types.len(), "parameter"),
                params.len()
            ));
        }
        for (known, &ty) in known.iter_mut().zip(old_types) {
            known.get_or_insert(ty);
        }
    }
    value_shape(env, body, &params, Slot::Defn(name))?;
    let fallback = if params.len() == old_types.len() {
        old_types
    } else {
        &[]
    };
    let types = decide(env, &params, known, fallback, body)?;
    let (result, lambda, callees) = lambda(env, body, &params, &types)?;
    let uses: Vec<String> = callees.iter().map(|defn| defn.name.clone()).collect();
    let calls = |name: &str| env.defn(name).map(|defn| defn.uses.as_slice());
    if let Some(path) = path_back(&calls, name, &uses) {
        return Err(calls_itself(name, &path));
    }
    if let Some((old, caller)) = called
        && (&types, result) != (&old.types, old.result)
    {
        return Err(format!(
            "{name} is {}, and {caller} calls it, so it can't become {}",
            arrow(&old.types, old.result),
            arrow(&types, result)
        ));
    }
    Ok(Signed {
        params,
        types,
        result,
        lambda,
        uses,
    })
}

/// The types of a defn's parameters: those in `known`, what the body
/// decides, and for one it leaves open, the one in `old`, if the body allows
/// that. One at a time, since each can decide others.
fn decide(
    env: &Env,
    params: &[String],
    mut known: Vec<Option<Type>>,
    old: &[Type],
    body: &Form,
) -> Checked<Vec<Type>> {
    loop {
        let possible = infer(env, params, &known, body);
        let Some(i) = possible.iter().position(|types| types.len() != 1) else {
            return Ok(possible.into_iter().flatten().collect());
        };
        match old.get(i) {
            Some(ty) if possible[i].contains(ty) => known[i] = Some(*ty),
            _ => return Err(undecided(&params[i], &possible[i])),
        }
    }
}

/// Why a parameter needs its type written: the body allows each of these.
fn undecided(param: &str, possible: &[Type]) -> String {
    let written: Vec<String> = possible
        .iter()
        .map(|ty| format!("({param} {ty})"))
        .collect();
    let (last, rest) = written
        .split_last()
        .map_or(("", &[][..]), |(last, rest)| (last.as_str(), rest));
    format!(
        "nothing in the body decides the type of {param}: write it as {} or {last}",
        rest.join(", ")
    )
}

/// A vector of parameters, each a name, or a name and its type, as
/// `(x Int)`.
fn params_and_types(params: &Form) -> Checked<(Vec<String>, Vec<Option<Type>>)> {
    let Form::Vector(forms) = params else {
        return Err(format!("{params} is not a vector of parameters"));
    };
    let mut names = Vec::with_capacity(forms.len());
    let mut types = Vec::with_capacity(forms.len());
    for form in forms {
        let (name, ty) = match form {
            Form::Symbol(_) => (form, None),
            Form::List(pair) if matches!(pair.as_slice(), [Form::Symbol(_), _]) => {
                let known = match &pair[1] {
                    Form::Symbol(ty) => Type::named(ty),
                    _ => None,
                };
                let ty = known.ok_or_else(|| {
                    format!(
                        "{} is not a type: a parameter is an Int, a Bool or a Str",
                        pair[1]
                    )
                })?;
                (&pair[0], Some(ty))
            }
            _ => {
                return Err(format!(
                    "{form} is not a parameter: it's a name, or a name and a type, as (x Int)"
                ));
            }
        };
        names.push(name.clone());
        types.push(ty);
    }
    Ok((params_of(&Form::Vector(names))?, types))
}

/// Why a defn can't be what `path` shows it calling itself through.
fn calls_itself(name: &str, path: &[String]) -> String {
    format!("{name} can't call itself: {}", path.join(" -> "))
}

/// The path from `name` back to itself, if a definition naming `uses`
/// would close one.
pub(crate) fn cycle(env: &Env, name: &str, uses: &[String]) -> Option<Vec<String>> {
    path_back(
        &|name| env.binding(name).map(|binding| binding.uses.as_slice()),
        name,
        uses,
    )
}

/// The path from `name`, which has `uses`, back to itself, where `uses_of`
/// gives what each name uses.
fn path_back<'e>(
    uses_of: &impl Fn(&str) -> Option<&'e [String]>,
    name: &str,
    uses: &[String],
) -> Option<Vec<String>> {
    let mut path = vec![name.to_string()];
    let mut seen = HashSet::new();
    reaches(uses_of, uses, name, &mut path, &mut seen).then_some(path)
}

fn reaches<'e>(
    uses_of: &impl Fn(&str) -> Option<&'e [String]>,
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
                reason = "a definition's uses were bound when it was checked, and nothing drops one from Env yet"
            )]
            let uses = uses_of(next).expect("a definition uses only what's bound");
            if reaches(uses_of, uses, target, path, seen) {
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
    if env.defn(name).is_some() {
        return Err(format!("{name} is a defn"));
    }
    Ok(name)
}

/// A signature's parameter types, as `(Bool, Int, Int)`.
pub(crate) fn signature(types: &[Type]) -> String {
    let types: Vec<String> = types.iter().map(Type::to_string).collect();
    format!("({})", types.join(", "))
}

/// A function's type, as `(Int, Int) -> Bool`.
pub(crate) fn arrow(params: &[Type], result: Type) -> String {
    format!("{} -> {result}", signature(params))
}

/// Whether a symbol can name a binding, a defgraph, a defn or a parameter.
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

/// The names a checked definition depends on, at any depth, for the cycle
/// check. A name it only reads isn't one of them, since a read has the
/// value from before the instant, or from when the definition was built: a
/// snapshot's or a filter's cells, a `sample` and a `default`. So a loop
/// through a read is no cycle.
pub(crate) fn uses(env: &Env, definition: &Form) -> Vec<String> {
    let mut names = Vec::new();
    named(env, definition, &mut names);
    names
}

fn named(env: &Env, form: &Form, names: &mut Vec<String>) {
    let forms = match form {
        Form::Symbol(name) => return names.push(name.clone()),
        Form::Literal(_) | Form::Vector(_) => return,
        Form::List(forms) => forms,
    };
    // The head of a checked list is a function's name, not a binding's.
    let Some((Form::Symbol(function), args)) = forms.split_first() else {
        return;
    };
    if reads(function) {
        return;
    }
    if let Some(combinator) = Combinator::named(function) {
        // The first argument is the function, which isn't a binding and
        // names none, and what follows any streams is cells it reads.
        let depends = match combinator.streams() {
            0 => args.len(),
            streams => streams,
        };
        for arg in args.iter().skip(1).take(depends) {
            named(env, arg, names);
        }
    } else if let Some(graph) = env.graphdef(function) {
        // A call depends on the arguments its body depends on.
        let params = uses(env, &graph.body);
        for (param, arg) in graph.params.iter().zip(args) {
            if params.contains(param) {
                named(env, arg, names);
            }
        }
    } else {
        // A hold: its stream, and its initial value.
        for arg in args {
            named(env, arg, names);
        }
    }
}

/// The defns a checked expression calls, in a fn or by name in a function
/// slot. Unlike [`uses`], it looks everywhere, in what's only read too,
/// since a call is checked against its defn's type wherever it is.
pub(crate) fn calls(env: &Env, form: &Form) -> Vec<String> {
    let mut names = Vec::new();
    called(env, form, &mut names);
    names
}

fn called(env: &Env, form: &Form, names: &mut Vec<String>) {
    let Form::List(forms) = form else {
        return;
    };
    let mut call = |name: &String| {
        if env.defn(name).is_some() {
            names.push(name.clone());
        }
    };
    if let Some(Form::Symbol(head)) = forms.first() {
        call(head);
        if let Some(Form::Symbol(function)) = forms.get(1)
            && Combinator::named(head).is_some()
        {
            call(function);
        }
    }
    for form in forms {
        called(env, form, names);
    }
}
