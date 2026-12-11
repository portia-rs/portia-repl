//! Dispatch of one stream to many consumers by a key each event carries:
//! the dual of `switch_stream`, which picks one source for one consumer.
//!
//! Portia has no router yet, so this one is built from filters: each select
//! is a filter over the shared stream, so dispatch costs one filter per
//! select, and each select clones the event's `Rc`. It meets the laws in
//! Portia's `portia/tests/route.rs`, and the REPL reaches it only through
//! [`Router::new`] and [`Router::select_fresh`], so Portia's router can
//! replace this file.

use std::cell::Cell as StdCell;
use std::rc::Rc;

use portia::prelude::*;
use portia::{Shared, Trace};

/// A key a router minted. No two selects share one.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Trace)]
pub struct Key(u64);

/// Routes each event of a shared stream to the select its key names.
pub struct Router<A: 'static> {
    source: Shared<Rc<A>>,
    key: fn(&A) -> Option<Key>,
    /// Minting names a consumer; no cell depends on it.
    next: Rc<StdCell<u64>>,
}

impl<A: 'static> Clone for Router<A> {
    fn clone(&self) -> Self {
        Router {
            source: self.source,
            key: self.key,
            next: self.next.clone(),
        }
    }
}

impl<A: 'static> Router<A> {
    /// A router over `source`, where `key` gives the key an event is for,
    /// if any.
    pub fn new(source: Shared<Rc<A>>, key: fn(&A) -> Option<Key>) -> Router<A> {
        Router {
            source,
            key,
            next: Rc::default(),
        }
    }

    /// Mints a key nobody else holds, and the stream of the events for it:
    /// `filter (λa. key a == Some k) source`. Built during a transaction, it
    /// sees that transaction's event, as everything built at t does, but no
    /// event can carry a key before it's minted.
    pub fn select_fresh(&self, b: &mut BuildContext) -> (Key, Stream<Rc<A>>) {
        let k = Key(self.next.get());
        self.next.set(k.0 + 1);
        let key = self.key;
        let selected = self.source.filter(move |a| key(a) == Some(k)).node(b);
        (k, selected)
    }
}
