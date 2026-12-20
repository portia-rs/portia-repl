//! The function registry: each entry's signature, which the REPL checks,
//! and its function over [`Value`]s, which the graph lifts.
//!
//! A function trusts the checks for its arguments' types.
//!
//! No polymorphism: a signature names concrete types, and an operation over
//! two types is two entries under one name, which the checks choose between by
//! the types of its arguments. Every function is total, since a panic in a
//! cell's function poisons the runtime: arithmetic wraps, and `div 0` and
//! `mod 0` are 0.

use crate::ty::{Type, Value};

/// A function of its arguments' values, which take the types its signature
/// names, and no more than three of them.
pub type Apply = fn(&[Value]) -> Value;

/// A registry entry.
pub struct Function {
    /// What a `fn` calls it.
    pub name: &'static str,
    /// The argument types, in order.
    pub params: &'static [Type],
    /// The result type.
    pub result: Type,
    /// The result, from the arguments.
    pub apply: Apply,
    /// What `help` says of it; the signatures of one name share it.
    pub doc: &'static Doc,
}

/// A function's help, written as Markdown: parameter names and code in
/// backticks.
pub struct Doc {
    /// A call with named parameters, such as `(mod a n)`.
    pub usage: &'static str,
    /// One line, for `(help fns)`.
    pub summary: &'static str,
    /// The lines of `(help name)`, after the usage and the signatures.
    pub detail: &'static [&'static str],
}

/// The functions called `name`, one per signature.
pub fn named(name: &str) -> impl Iterator<Item = &'static Function> {
    FUNCTIONS.iter().filter(move |f| f.name == name)
}

/// Every function, in the order `help` lists them; the signatures of one
/// name are next to each other.
#[must_use]
pub fn all() -> &'static [Function] {
    FUNCTIONS
}

const ADD: Doc = Doc {
    usage: "(add a b)",
    summary: "`a` + `b`, wrapping on overflow",
    detail: &[
        "Adds `a` and `b`. On overflow it wraps around, since a function in",
        "the graph must never panic.",
    ],
};

const SUB: Doc = Doc {
    usage: "(sub a b)",
    summary: "`a` - `b`, wrapping on overflow",
    detail: &[
        "Subtracts `b` from `a`. On overflow it wraps around, since a function",
        "in the graph must never panic.",
    ],
};

const MUL: Doc = Doc {
    usage: "(mul a b)",
    summary: "`a` * `b`, wrapping on overflow",
    detail: &[
        "Multiplies `a` by `b`. On overflow it wraps around, since a function",
        "in the graph must never panic.",
    ],
};

const DIV: Doc = Doc {
    usage: "(div a n)",
    summary: "the quotient of `a` / `n`, the one `mod` is the remainder of",
    detail: &[
        "The quotient of `a` divided by `n`, the one `mod` gives the remainder",
        "of: for `n` other than 0, `(add (mul n (div a n)) (mod a n))` is `a`.",
        "So `(div -7 3)` is -3, not -2. `(div a 0)` is 0, and on overflow it",
        "wraps around, since a function in the graph must never panic.",
    ],
};

const MOD: Doc = Doc {
    usage: "(mod a n)",
    summary: "the remainder of `a` / `n`, never negative",
    detail: &[
        "The remainder of `a` divided by `n`, never negative, so `(mod -7 3)`",
        "is 2. `(mod a 0)` is 0, since a function in the graph must never",
        "panic.",
    ],
};

const NEG: Doc = Doc {
    usage: "(neg a)",
    summary: "the negation of `a`, wrapping on overflow",
    detail: &[
        "The negation of `a`. On overflow it wraps around, since a function in",
        "the graph must never panic.",
    ],
};

const EQ: Doc = Doc {
    usage: "(eq a b)",
    summary: "whether `a` and `b` are equal",
    detail: &["Whether `a` and `b` are equal, as integers or as strings."],
};

const GT: Doc = Doc {
    usage: "(gt a b)",
    summary: "whether `a` > `b`",
    detail: &["Whether `a` is greater than `b`."],
};

const AND: Doc = Doc {
    usage: "(and p q)",
    summary: "whether `p` and `q` are both true",
    detail: &["Whether `p` and `q` are both true."],
};

const OR: Doc = Doc {
    usage: "(or p q)",
    summary: "whether `p` or `q` or both are true",
    detail: &["Whether `p` or `q` or both are true."],
};

const NOT: Doc = Doc {
    usage: "(not p)",
    summary: "the opposite of `p`",
    detail: &["The opposite of `p`."],
};

const IF: Doc = Doc {
    usage: "(if c a b)",
    summary: "`a` when `c` is true, else `b`",
    detail: &[
        "`a` when `c` is true, else `b`. Both `a` and `b` are live cells,",
        "computed at every step: `if` picks between them, it doesn't skip one.",
    ],
};

const STR: Doc = Doc {
    usage: "(str n)",
    summary: "`n` in decimal",
    detail: &["`n` in decimal, with a `-` if it's negative."],
};

const CAT: Doc = Doc {
    usage: "(cat s t)",
    summary: "`s` followed by `t`",
    detail: &["`s` followed by `t`."],
};

use Type::{Bool, Int, Str};

const FUNCTIONS: &[Function] = &[
    Function {
        name: "add",
        doc: &ADD,
        params: &[Int, Int],
        result: Int,
        apply: |a| Value::Int(a[0].int().wrapping_add(a[1].int())),
    },
    Function {
        name: "sub",
        doc: &SUB,
        params: &[Int, Int],
        result: Int,
        apply: |a| Value::Int(a[0].int().wrapping_sub(a[1].int())),
    },
    Function {
        name: "mul",
        doc: &MUL,
        params: &[Int, Int],
        result: Int,
        apply: |a| Value::Int(a[0].int().wrapping_mul(a[1].int())),
    },
    Function {
        name: "div",
        doc: &DIV,
        params: &[Int, Int],
        result: Int,
        apply: |a| {
            let (x, y) = (a[0].int(), a[1].int());
            Value::Int(if y == 0 { 0 } else { x.wrapping_div_euclid(y) })
        },
    },
    Function {
        name: "mod",
        doc: &MOD,
        params: &[Int, Int],
        result: Int,
        apply: |a| Value::Int(a[0].int().checked_rem_euclid(a[1].int()).unwrap_or(0)),
    },
    Function {
        name: "neg",
        doc: &NEG,
        params: &[Int],
        result: Int,
        apply: |a| Value::Int(a[0].int().wrapping_neg()),
    },
    Function {
        name: "eq",
        doc: &EQ,
        params: &[Int, Int],
        result: Bool,
        apply: |a| Value::Bool(a[0] == a[1]),
    },
    Function {
        name: "eq",
        doc: &EQ,
        params: &[Str, Str],
        result: Bool,
        apply: |a| Value::Bool(a[0] == a[1]),
    },
    Function {
        name: "gt",
        doc: &GT,
        params: &[Int, Int],
        result: Bool,
        apply: |a| Value::Bool(a[0].int() > a[1].int()),
    },
    Function {
        name: "and",
        doc: &AND,
        params: &[Bool, Bool],
        result: Bool,
        apply: |a| Value::Bool(a[0].bool() && a[1].bool()),
    },
    Function {
        name: "or",
        doc: &OR,
        params: &[Bool, Bool],
        result: Bool,
        apply: |a| Value::Bool(a[0].bool() || a[1].bool()),
    },
    Function {
        name: "not",
        doc: &NOT,
        params: &[Bool],
        result: Bool,
        apply: |a| Value::Bool(!a[0].bool()),
    },
    Function {
        name: "if",
        doc: &IF,
        params: &[Bool, Int, Int],
        result: Int,
        apply: choose,
    },
    Function {
        name: "if",
        doc: &IF,
        params: &[Bool, Str, Str],
        result: Str,
        apply: choose,
    },
    Function {
        name: "str",
        doc: &STR,
        params: &[Int],
        result: Str,
        apply: |a| Value::Str(a[0].int().to_string()),
    },
    Function {
        name: "cat",
        doc: &CAT,
        params: &[Str, Str],
        result: Str,
        apply: |a| Value::Str(format!("{}{}", a[0].str(), a[1].str())),
    },
];

/// `if`, of either type: the arguments are read by reference, so the choice
/// is a clone.
fn choose(a: &[Value]) -> Value {
    if a[0].bool() {
        a[1].clone()
    } else {
        a[2].clone()
    }
}
