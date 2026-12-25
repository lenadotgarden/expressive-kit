//! The undo log: take an op back out of the folded state without cloning the state.
//!
//! Lilac validated a write by cloning the whole state, applying the ops to the clone and deriving twice
//! (275 ms at 50 000 ops, measured). An [`Undo`] instead records, while a domain folds one op, how to put each
//! touched entry back. Rolling back costs the size of the change, not the size of the state.
//!
//! A domain opts in by overriding [`Domain::apply_undoable`](crate::Domain::apply_undoable); the default
//! implementation is correct for every domain but clones the state once per op.

type Step<S> = Box<dyn FnOnce(&mut S) + Send>;

/// A stack of inverse steps over a state `S`, newest last.
pub struct Undo<S> {
    steps: Vec<Step<S>>,
}

impl<S> Default for Undo<S> {
    fn default() -> Self {
        Undo { steps: Vec::new() }
    }
}

impl<S> std::fmt::Debug for Undo<S> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Undo")
            .field("steps", &self.steps.len())
            .finish()
    }
}

impl<S> Undo<S> {
    /// An empty log.
    pub fn new() -> Self {
        Self::default()
    }

    /// Record how to reverse the change that was just made. Steps run newest first on [`Undo::unwind`].
    pub fn record(&mut self, f: impl FnOnce(&mut S) + Send + 'static) {
        self.steps.push(Box::new(f));
    }

    /// Number of recorded steps.
    pub fn len(&self) -> usize {
        self.steps.len()
    }

    /// Whether nothing was recorded.
    pub fn is_empty(&self) -> bool {
        self.steps.is_empty()
    }

    /// Run every recorded step, newest first, and empty the log.
    pub fn unwind(&mut self, state: &mut S) {
        while let Some(step) = self.steps.pop() {
            step(state);
        }
    }

    /// Forget the recorded steps (the change is kept).
    pub fn discard(&mut self) {
        self.steps.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn steps_run_newest_first_and_empty_the_log() {
        let mut state = vec![1];
        let mut undo = Undo::<Vec<i32>>::new();
        state.push(2);
        undo.record(|s| {
            s.pop();
        });
        state.push(3);
        undo.record(|s| {
            assert_eq!(s.last(), Some(&3));
            s.pop();
        });
        assert_eq!(undo.len(), 2);
        undo.unwind(&mut state);
        assert_eq!(state, vec![1]);
        assert!(undo.is_empty());
    }

    #[test]
    fn discard_keeps_the_change() {
        let mut state = vec![1];
        let mut undo = Undo::<Vec<i32>>::new();
        state.push(2);
        undo.record(|s| {
            s.pop();
        });
        undo.discard();
        undo.unwind(&mut state);
        assert_eq!(state, vec![1, 2]);
    }
}
