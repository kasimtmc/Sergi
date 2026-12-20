//! The editor's undo and redo: a list of edit stacks and where it is; a slider's drag shows a live value and
//! becomes one step when let go.

use crate::EditStack;

#[derive(Clone, Debug, PartialEq)]
pub struct History {
    steps: Vec<EditStack>,
    at: usize,
    live: Option<EditStack>,
}

impl Default for History {
    fn default() -> History {
        History::new()
    }
}

impl History {
    pub fn new() -> History {
        History { steps: vec![EditStack::default()], at: 0, live: None }
    }

    /// The last step taken (what undo goes back from).
    pub fn current(&self) -> &EditStack {
        &self.steps[self.at]
    }

    /// What the preview shows: a slider's live value while it is dragged, else the current step.
    pub fn shown(&self) -> &EditStack {
        self.live.as_ref().unwrap_or(&self.steps[self.at])
    }

    pub fn push(&mut self, stack: EditStack) {
        self.live = None;
        if stack == *self.current() {
            return;
        }
        self.steps.truncate(self.at + 1);
        self.steps.push(stack);
        self.at += 1;
    }

    pub fn set_live(&mut self, stack: EditStack) {
        self.live = Some(stack);
    }

    pub fn commit_live(&mut self) {
        if let Some(s) = self.live.take() {
            self.push(s);
        }
    }

    pub fn can_undo(&self) -> bool {
        self.at > 0
    }

    pub fn can_redo(&self) -> bool {
        self.at + 1 < self.steps.len()
    }

    pub fn undo(&mut self) -> bool {
        self.live = None;
        let ok = self.can_undo();
        if ok {
            self.at -= 1;
        }
        ok
    }

    pub fn redo(&mut self) -> bool {
        self.live = None;
        let ok = self.can_redo();
        if ok {
            self.at += 1;
        }
        ok
    }

    /// Different from the original photo (what leaving asks about).
    pub fn changed(&self) -> bool {
        !self.shown().is_identity()
    }
}
