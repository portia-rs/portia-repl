//! The value language: what a `fn` in a combinator's function slot compiles to.
//!
//! A [`Func`] is a tree, not a closure, so it's data: the graph holds it in
//! a constant cell, the node reads it from there, and an editor can one day
//! show it. The checks typed every node of the tree against what it's
//! applied to, so evaluating it trusts the types as registry functions do.

use std::rc::Rc;

use portia::Trace;

use crate::registry::Apply;
use crate::ty::Value;

/// A function of values: the body of a `fn` or a `defn`, over its
/// parameters, and the functions of the `defn`s it calls. The graph keeps
/// each `defn`'s in a cell of its own, and links it in from there.
#[derive(Clone, Debug, Trace)]
pub struct Func {
    body: Rc<Expr>,
    callees: Vec<Func>,
}

impl Func {
    /// A function whose body is `body`, with none of its callees linked.
    #[must_use]
    pub fn new(body: Expr) -> Func {
        Func {
            body: Rc::new(body),
            callees: Vec::new(),
        }
    }

    /// The function with its next callee linked, in the order its body
    /// numbers them.
    #[must_use]
    pub fn link(&self, callee: &Func) -> Func {
        let mut linked = self.clone();
        linked.callees.push(callee.clone());
        linked
    }

    /// The body's value, with `args` for the parameters, in order.
    #[must_use]
    pub fn call(&self, args: &[Value]) -> Value {
        self.body.eval(args, &self.callees)
    }
}

/// A `fn`'s or a `defn`'s body, checked: what each form in it came to.
#[derive(Debug, Trace)]
pub enum Expr {
    /// The parameter at this position.
    Arg(usize),
    /// A literal.
    Const(Value),
    /// A registry function, of the values of its arguments.
    Apply(#[trace(skip)] Apply, Vec<Expr>),
    /// A `defn`, by its place among the function's callees, of the values
    /// of its arguments.
    Call(usize, Vec<Expr>),
}

impl Expr {
    fn eval(&self, args: &[Value], callees: &[Func]) -> Value {
        let all = |exprs: &[Expr]| -> Vec<Value> {
            exprs.iter().map(|expr| expr.eval(args, callees)).collect()
        };
        match self {
            Expr::Arg(i) => args[*i].clone(),
            Expr::Const(value) => value.clone(),
            Expr::Apply(apply, exprs) => apply(&all(exprs)),
            Expr::Call(i, exprs) => callees[*i].call(&all(exprs)),
        }
    }
}
