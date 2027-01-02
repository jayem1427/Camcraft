//! What one question to the document reads many times, kept until the question
//! is answered. A stamp walks back through the setups for its stock, and a
//! verdict on the program reads the stamp of each operation at each setup, so a
//! job of thirty setups asked the same things many thousand times.
//!
//! [`one_read`] marks a question: a function that changes nothing in the world.
//! The answers go when the outermost question ends, so no edit can meet an old
//! one, and outside a question nothing is kept.
//! Provenance: our own design; no vendor material.

use std::cell::RefCell;
use std::collections::HashMap;
use std::hash::Hash;

use flecs_ecs::prelude::{Entity, World};

use crate::operation::OpStatus;
use crate::setup_stock::StockSource;

#[derive(Default)]
pub(crate) struct Kept {
    pub status: HashMap<Entity, OpStatus>,
    pub source: HashMap<String, Option<StockSource>>,
    pub stop: HashMap<String, Option<String>>,
    pub origin: HashMap<(Option<String>, bool), Option<(String, String)>>,
}

thread_local! {
    /// The world of the question that is open on this thread, and its answers.
    static OPEN: RefCell<Option<(usize, Kept)>> = const { RefCell::new(None) };
}

fn of(world: &World) -> usize {
    world.ptr_mut() as usize
}

/// Answer `f`, a question that changes nothing in `world`.
pub fn one_read<R>(world: &World, f: impl FnOnce() -> R) -> R {
    struct Before(Option<(usize, Kept)>);
    impl Drop for Before {
        fn drop(&mut self) {
            OPEN.with(|o| *o.borrow_mut() = self.0.take());
        }
    }
    if OPEN.with(|o| o.borrow().as_ref().is_some_and(|(w, _)| *w == of(world))) {
        return f();
    }
    let _before = Before(OPEN.with(|o| o.borrow_mut().replace((of(world), Kept::default()))));
    f()
}

/// The answer of `read` for `key`, from the open question if it was asked there before.
pub(crate) fn kept<K: Hash + Eq, V: Clone>(world: &World, in_: fn(&mut Kept) -> &mut HashMap<K, V>, key: K, read: impl FnOnce() -> V) -> V {
    let with = |f: &mut dyn FnMut(&mut HashMap<K, V>)| {
        OPEN.with(|o| o.borrow_mut().as_mut().filter(|(w, _)| *w == of(world)).map(|(_, k)| f(in_(k))));
    };
    let mut found = None;
    with(&mut |m| found = m.get(&key).cloned());
    if let Some(found) = found {
        return found;
    }
    let value = read();
    let mut put = Some((key, value.clone()));
    with(&mut |m| {
        if let Some((k, v)) = put.take() {
            m.insert(k, v);
        }
    });
    value
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    #[test]
    fn an_answer_is_kept_in_one_question_and_goes_with_it() {
        let (world, other) = (World::new(), World::new());
        let asked = Cell::new(0);
        let ask = |w: &World| {
            kept(w, |k| &mut k.stop, "A".into(), || {
                asked.set(asked.get() + 1);
                Some(asked.get().to_string())
            })
        };
        assert_ne!(ask(&world), ask(&world), "no question is open");
        one_read(&world, || {
            let first = ask(&world);
            assert_eq!(one_read(&world, || ask(&world)), first, "a question in the question");
            assert_eq!(ask(&world), first);
            assert_ne!(one_read(&other, || ask(&other)), first, "another document");
            assert_eq!(ask(&world), first, "and back");
        });
        let n = asked.get();
        one_read(&world, || ask(&world));
        assert_eq!(asked.get(), n + 1, "the next question reads again");
    }
}
