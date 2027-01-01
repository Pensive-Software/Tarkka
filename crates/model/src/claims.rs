//! Claims that controls on screen hold on the failures they'd show, so a failure one of them
//! shows doesn't also toast.
//!
//! A claim says someone is looking at the control. One the user can come back to later, such as
//! a Git button or a title bar, claims while it's drawn in the active window, from one frame to
//! the next. A control whose call answers at once, such as creating a file or opening
//! `settings.toml`, may instead claim until the call answers, for as long as it's there: the
//! user clicked it a moment ago and is still looking at that window.

use std::{
    cell::RefCell,
    collections::HashMap,
    hash::Hash,
    rc::{Rc, Weak},
};

use futures::channel::oneshot;

/// How many claims are held on each `K`, such as a kind of Git work in a worktree. A
/// [`crate::Failure`] made with one is held without a toast while a claim on its key is held.
pub struct Claims<K = ()>(Rc<RefCell<State<K>>>);

struct State<K> {
    counts: HashMap<K, usize>,
    /// What waits for the next claim on each.
    waiting: HashMap<K, oneshot::Sender<()>>,
}

impl<K> Clone for Claims<K> {
    fn clone(&self) -> Self {
        Self(self.0.clone())
    }
}

impl<K> Default for Claims<K> {
    fn default() -> Self {
        Self(Rc::new(RefCell::new(State {
            counts: HashMap::new(),
            waiting: HashMap::new(),
        })))
    }
}

impl<K: Eq + Hash + Clone + 'static> Claims<K> {
    /// A claim on `key`, held until it's dropped.
    pub fn claim(&self, key: K) -> Claim {
        let mut state = self.0.borrow_mut();
        *state.counts.entry(key.clone()).or_default() += 1;
        if let Some(waiting) = state.waiting.remove(&key) {
            waiting.send(()).ok();
        }
        let state = Rc::downgrade(&self.0);
        Claim(Some(Box::new(move || release(&state, &key))))
    }

    pub fn claimed(&self, key: &K) -> bool {
        self.0.borrow().counts.contains_key(key)
    }

    /// Resolves at the next claim on `key`. Only the latest call for a key does.
    pub(crate) fn next(&self, key: K) -> oneshot::Receiver<()> {
        let (claimed, next) = oneshot::channel();
        self.0.borrow_mut().waiting.insert(key, claimed);
        next
    }
}

fn release<K: Eq + Hash>(state: &Weak<RefCell<State<K>>>, key: &K) {
    let Some(state) = state.upgrade() else {
        return;
    };
    let counts = &mut state.borrow_mut().counts;
    if let Some(count) = counts.get_mut(key) {
        *count -= 1;
        if *count == 0 {
            counts.remove(key);
        }
    }
}

/// One control's claim on the failures it shows, held while it's on screen.
pub struct Claim(Option<Box<dyn FnOnce()>>);

impl Drop for Claim {
    fn drop(&mut self) {
        if let Some(release) = self.0.take() {
            release();
        }
    }
}

#[cfg(test)]
mod tests;
