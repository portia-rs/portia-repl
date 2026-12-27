//! The types of a `defn`'s parameters, worked out from its body.
//!
//! Each parameter and each expression in the body starts with every type it
//! might have, and each call with every signature of its function. A call
//! drops the signatures its arguments or its result can't have, and what's
//! left narrows them in turn, until nothing changes. There's no
//! generalizing: a parameter left with more than one type is one the body
//! doesn't decide.
//!
//! This only decides types. A body that has no types it can check with is
//! left as it is, for the checks to refuse as they would with the types
//! written out.

use crate::env::Env;
use crate::read::Form;
use crate::registry;
use crate::ty::Type;

/// The types each of `params` can have in `body`, in order: one, if `known`
/// or the body decides it. The body has passed the checks that need no
/// types.
pub(crate) fn infer(
    env: &Env,
    params: &[String],
    known: &[Option<Type>],
    body: &Form,
) -> Vec<Vec<Type>> {
    let mut taken = Body {
        env,
        params,
        terms: known
            .iter()
            .map(|known| known.map_or_else(|| Type::ALL.to_vec(), |ty| vec![ty]))
            .collect(),
        calls: Vec::new(),
    };
    taken.term(body);
    let Body {
        mut terms,
        mut calls,
        ..
    } = taken;
    // Each time round, a term loses a type, so this ends.
    while calls.iter_mut().any(|call| call.narrow(&mut terms)) {}
    terms.truncate(params.len());
    terms
}

/// A body taken apart.
struct Body<'a> {
    env: &'a Env,
    params: &'a [String],
    /// The types each term can still have: the parameters, and then the
    /// literals and calls.
    terms: Vec<Vec<Type>>,
    calls: Vec<Call<'a>>,
}

impl Body<'_> {
    /// The place among the terms of what `form` is.
    fn term(&mut self, form: &Form) -> usize {
        let types = match form {
            Form::Literal(literal) => vec![literal.ty()],
            Form::Symbol(name) => {
                if let Some(i) = self.params.iter().position(|param| param == name) {
                    return i;
                }
                Type::ALL.to_vec()
            }
            Form::List(forms) => {
                if let Some((Form::Symbol(function), args)) = forms.split_first() {
                    let args = args.iter().map(|arg| self.term(arg)).collect();
                    let registered = registry::named(function).map(|f| (f.params, f.result));
                    let defn = self.env.defn(function);
                    let defn = defn.map(|defn| (defn.types.as_slice(), defn.result));
                    self.calls.push(Call {
                        args,
                        result: self.terms.len(),
                        signatures: registered.chain(defn).collect(),
                    });
                }
                Type::ALL.to_vec()
            }
            Form::Vector(_) => Type::ALL.to_vec(),
        };
        self.terms.push(types);
        self.terms.len() - 1
    }
}

/// A call: its arguments and its result, by their places among the terms,
/// and the signatures it can still have.
struct Call<'a> {
    args: Vec<usize>,
    result: usize,
    signatures: Vec<(&'a [Type], Type)>,
}

impl Call<'_> {
    /// Drops what the call and its terms rule out of each other, and says
    /// whether a term lost a type. If no signature fits there's a mistake in
    /// the body, and each term is narrowed by them all on its own, so that
    /// the checks can say what the mistake is.
    fn narrow(&mut self, terms: &mut [Vec<Type>]) -> bool {
        let fits = |(params, result): &(&[Type], Type)| {
            let mut args = self.args.iter().zip(*params);
            terms[self.result].contains(result)
                && args.all(|(&arg, param)| terms[arg].contains(param))
        };
        if self.signatures.iter().any(fits) {
            self.signatures.retain(fits);
        }
        let mut narrowed = keep(&mut terms[self.result], |ty| {
            self.signatures.iter().any(|(_, result)| *result == ty)
        });
        for (i, &arg) in self.args.iter().enumerate() {
            narrowed |= keep(&mut terms[arg], |ty| {
                self.signatures.iter().any(|(params, _)| params[i] == ty)
            });
        }
        narrowed
    }
}

/// Keeps the types `allowed` says to, and says whether any went. If that
/// would be all of them there's a mistake in the body, such as one parameter
/// passed as two types, and they stay.
fn keep(types: &mut Vec<Type>, allowed: impl Fn(Type) -> bool) -> bool {
    if !types.iter().any(|&ty| allowed(ty)) {
        return false;
    }
    let before = types.len();
    types.retain(|&ty| allowed(ty));
    types.len() < before
}
