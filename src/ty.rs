//! The REPL's types: [`Type`], the tag the checks reason with, and
//! [`Value`], what the graph carries.
//!
//! Every cell in the graph is a [`Node`], a cell of `Value`, so the graph is
//! erased and the checks are what keep it typed. Every `match` on `Type` or
//! `Value` is a place a new type has to be added.
//!
//! So a match here names every arm, and the lint below holds this module to
//! it: a new type is then a compile error at every match that needs it.

#![warn(clippy::wildcard_enum_match_arm)]

use core::fmt;

use portia::{Cell, Trace};

/// The static description of a binding.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Trace)]
pub enum Type {
    /// An `i64`.
    Int,
    /// A `bool`.
    Bool,
    /// A `String`.
    Str,
}

impl fmt::Display for Type {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Type::Int => "Int",
            Type::Bool => "Bool",
            Type::Str => "Str",
        })
    }
}

/// A binding's storage: a cell of values, whose [`Type`] the REPL records
/// beside it.
pub type Node = Cell<Value>;

/// A value: what a literal in a command writes, and what every cell in the
/// graph carries.
#[derive(Clone, Debug, PartialEq, Eq, Trace)]
pub enum Value {
    /// An integer, such as `-3`.
    Int(i64),
    /// `true` or `false`.
    Bool(bool),
    /// A string in double quotes, such as `"Fizz"`.
    Str(String),
}

impl Value {
    /// The value's type.
    #[must_use]
    pub fn ty(&self) -> Type {
        match self {
            Value::Int(_) => Type::Int,
            Value::Bool(_) => Type::Bool,
            Value::Str(_) => Type::Str,
        }
    }

    /// The `Int`. The REPL checked the type of every cell a function reads
    /// before it built the function, so any other arm is a bug in the
    /// checks; it panics in graph code, which poisons the runtime.
    #[must_use]
    pub fn int(&self) -> i64 {
        match self {
            Value::Int(n) => *n,
            other @ (Value::Bool(_) | Value::Str(_)) => mismatch(Type::Int, other),
        }
    }

    /// The `Bool`, as [`int`](Value::int).
    #[must_use]
    pub fn bool(&self) -> bool {
        match self {
            Value::Bool(p) => *p,
            other @ (Value::Int(_) | Value::Str(_)) => mismatch(Type::Bool, other),
        }
    }

    /// The `Str`, as [`int`](Value::int).
    #[must_use]
    pub fn str(&self) -> &str {
        match self {
            Value::Str(text) => text,
            other @ (Value::Int(_) | Value::Bool(_)) => mismatch(Type::Str, other),
        }
    }

    /// The value as a watch prints it: a string without its quotes.
    #[must_use]
    pub fn unquoted(&self) -> Unquoted<'_> {
        Unquoted(self)
    }
}

#[expect(
    clippy::unreachable,
    reason = "the checks typed every argument before its command reached the graph"
)]
fn mismatch(wanted: Type, got: &Value) -> ! {
    unreachable!("portia-repl: the checks passed a {got:?} where a {wanted} belongs")
}

/// A value as source: a string in its quotes.
impl fmt::Display for Value {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Value::Int(n) => write!(f, "{n}"),
            Value::Bool(p) => write!(f, "{p}"),
            Value::Str(text) => write!(f, "\"{text}\""),
        }
    }
}

/// [`Value::unquoted`].
pub struct Unquoted<'v>(&'v Value);

impl fmt::Display for Unquoted<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.0 {
            Value::Str(text) => f.write_str(text),
            value @ (Value::Int(_) | Value::Bool(_)) => write!(f, "{value}"),
        }
    }
}
