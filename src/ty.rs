//! The REPL's parallel enums: [`Type`], the data-free tag the REPL reasons
//! with, and [`Node`], the concrete Portia cell it wires. Every `match` on
//! them is a place a new type has to be added.
//!
//! [`Literal`] is one more enum with the same arms. It exists because a
//! literal in a command is typed too, and can't be erased.
//!
//! So a match here names every arm, and the lint below holds this module to
//! it: a new type is then a compile error at every match that needs it.

#![warn(clippy::wildcard_enum_match_arm)]

use core::fmt;

use portia::{BuildContext, Builder, Cell, Source, Trace};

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

/// A binding's storage: a concrete, fully monomorphized Portia cell.
#[derive(Clone, Copy, Debug, Trace)]
pub enum Node {
    /// An `Int` cell.
    IntCell(Cell<i64>),
    /// A `Bool` cell.
    BoolCell(Cell<bool>),
    /// A `Str` cell.
    StrCell(Cell<String>),
}

impl Node {
    /// The cell's type.
    #[must_use]
    pub fn ty(self) -> Type {
        match self {
            Node::IntCell(_) => Type::Int,
            Node::BoolCell(_) => Type::Bool,
            Node::StrCell(_) => Type::Str,
        }
    }

    /// The `Int` cell. The REPL checked the argument's [`Type`] before it
    /// sent the command, so any other arm is a bug in the checks; it panics
    /// in graph code, which poisons the runtime.
    #[must_use]
    pub fn int(self) -> Cell<i64> {
        match self {
            Node::IntCell(cell) => cell,
            other @ (Node::BoolCell(_) | Node::StrCell(_)) => mismatch(Type::Int, other),
        }
    }

    /// The `Bool` cell, as [`int`](Node::int).
    #[must_use]
    pub fn bool(self) -> Cell<bool> {
        match self {
            Node::BoolCell(cell) => cell,
            other @ (Node::IntCell(_) | Node::StrCell(_)) => mismatch(Type::Bool, other),
        }
    }

    /// The `Str` cell, as [`int`](Node::int).
    #[must_use]
    pub fn str(self) -> Cell<String> {
        match self {
            Node::StrCell(cell) => cell,
            other @ (Node::IntCell(_) | Node::BoolCell(_)) => mismatch(Type::Str, other),
        }
    }
}

#[expect(
    clippy::unreachable,
    reason = "the checks typed every argument before its command reached the graph"
)]
fn mismatch(wanted: Type, got: Node) -> ! {
    unreachable!("portia-repl: the checks passed a {got:?} where a {wanted} belongs")
}

/// A literal in a command: its syntax gives its [`Type`].
#[derive(Clone, Debug, PartialEq, Eq, Trace)]
pub enum Literal {
    /// An integer, such as `-3`.
    Int(i64),
    /// `true` or `false`.
    Bool(bool),
    /// A string in double quotes, such as `"Fizz"`.
    Str(String),
}

impl Literal {
    /// The literal's type.
    #[must_use]
    pub fn ty(&self) -> Type {
        match self {
            Literal::Int(_) => Type::Int,
            Literal::Bool(_) => Type::Bool,
            Literal::Str(_) => Type::Str,
        }
    }

    /// A constant cell holding the literal.
    pub fn constant(self, b: &mut BuildContext) -> Node {
        match self {
            Literal::Int(n) => Node::IntCell(b.constant(n)),
            Literal::Bool(p) => Node::BoolCell(b.constant(p)),
            Literal::Str(text) => Node::StrCell(b.constant(text)),
        }
    }

    /// A cell starting at the literal and holding each of `values` of its
    /// type after: an input's cell, over the values its sets carry. The
    /// REPL checked that a set's literal has its input's type, so the
    /// filter drops nothing.
    pub fn hold(self, b: &mut BuildContext, values: impl Source<Event = Literal>) -> Node {
        match self {
            Literal::Int(n) => Node::IntCell(
                values
                    .filter_map(|value| match value {
                        Literal::Int(n) => Some(n),
                        Literal::Bool(_) | Literal::Str(_) => None,
                    })
                    .hold(b, n),
            ),
            Literal::Bool(p) => Node::BoolCell(
                values
                    .filter_map(|value| match value {
                        Literal::Bool(p) => Some(p),
                        Literal::Int(_) | Literal::Str(_) => None,
                    })
                    .hold(b, p),
            ),
            Literal::Str(text) => Node::StrCell(
                values
                    .filter_map(|value| match value {
                        Literal::Str(text) => Some(text),
                        Literal::Int(_) | Literal::Bool(_) => None,
                    })
                    .hold(b, text),
            ),
        }
    }
}

impl fmt::Display for Literal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Literal::Int(n) => write!(f, "{n}"),
            Literal::Bool(p) => write!(f, "{p}"),
            Literal::Str(text) => write!(f, "\"{text}\""),
        }
    }
}
