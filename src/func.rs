//! The value language: what a `fn` in a lift's function slot compiles to.
//!
//! A [`Func`] is a tree, not a closure, so it's data: the graph holds it in
//! a constant cell, the lift reads it from there, and an editor can one day
//! show it. The checks typed every node of the tree against the cells it's
//! lifted over, so evaluating it trusts the types as registry functions do.

use std::rc::Rc;

use portia::Trace;

use crate::registry::Apply;
use crate::ty::Value;

/// A function of values: the body of a `fn`, over its parameters.
#[derive(Clone, Debug, Trace)]
pub struct Func(Rc<Expr>);

impl Func {
    /// A function whose body is `body`.
    #[must_use]
    pub fn new(body: Expr) -> Func {
        Func(Rc::new(body))
    }

    /// The body's value, with `args` for the parameters, in order.
    #[must_use]
    pub fn call(&self, args: &[Value]) -> Value {
        self.0.eval(args)
    }
}

/// A `fn`'s body, checked: what each form in it came to.
#[derive(Debug, Trace)]
pub enum Expr {
    /// The parameter at this position.
    Arg(usize),
    /// A literal.
    Const(Value),
    /// A registry function, of the values of its arguments.
    Apply(#[trace(skip)] Apply, Vec<Expr>),
}

impl Expr {
    fn eval(&self, args: &[Value]) -> Value {
        match self {
            Expr::Arg(i) => args[*i].clone(),
            Expr::Const(value) => value.clone(),
            Expr::Apply(apply, exprs) => {
                let values: Vec<Value> = exprs.iter().map(|expr| expr.eval(args)).collect();
                apply(&values)
            }
        }
    }
}
