//! Platform-independent, single-use dictation session. No text is persisted.
//! Deliberately omit `Debug` on content-bearing types to prevent accidental logging.
pub type SessionId = u64;
pub type AudioChunk = Vec<f32>; // mono at 16 kHz, normalized to [-1, 1]
pub type Transcript = String;

#[derive(Clone, PartialEq, Eq)]
pub struct TargetSnapshot {
    pub window: isize,
    pub pid: u32,
    pub field: Vec<i32>,
    pub app: String,
    pub role: String,
    pub safe: bool,
}

impl TargetSnapshot {
    fn eligible(&self) -> bool {
        self.safe && self.window != 0 && self.pid != 0 && !self.field.is_empty()
    }

    fn same_field(&self, other: &Self) -> bool {
        other.eligible()
            && self.window == other.window
            && self.pid == other.pid
            && self.field == other.field
    }
}

#[derive(Clone, PartialEq, Eq)]
pub struct Draft {
    pub raw: Transcript,
    pub text: String,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Delivery {
    /// OS accepted the input events, not proof that the app consumed them.
    Submitted,
    Uncertain,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Phase {
    #[default]
    Idle,
    Listening,
    Formatting,
    Ready,
    Attempted,
    Recoverable,
    Delivered,
}

#[derive(Default)]
pub struct Session {
    seq: SessionId,
    target: Option<TargetSnapshot>,
    phase: Phase,
    /// Last completed dictation, in RAM only; clear on discard, lock and exit.
    pub last: Option<Draft>,
}

impl Session {
    pub fn phase(&self) -> Phase {
        self.phase
    }

    pub fn begin(&mut self, target: TargetSnapshot) -> Option<SessionId> {
        if !matches!(
            self.phase,
            Phase::Idle | Phase::Recoverable | Phase::Delivered
        ) || !target.eligible()
        {
            return None;
        }
        self.seq = self.seq.checked_add(1)?;
        self.target = Some(target);
        self.phase = Phase::Listening;
        Some(self.seq)
    }

    pub fn stop(&mut self, id: SessionId) -> bool {
        if self.seq != id || self.phase != Phase::Listening {
            return false;
        }
        self.phase = Phase::Formatting;
        true
    }

    pub fn cancel(&mut self) {
        self.target = None;
        self.phase = Phase::Idle;
    }

    pub fn discard(&mut self) {
        self.cancel();
        self.last = None;
    }

    pub fn complete(&mut self, id: SessionId, draft: Draft) -> bool {
        if self.seq != id || self.phase != Phase::Formatting {
            return false;
        }
        if draft.raw.trim().is_empty() || draft.text.trim().is_empty() {
            self.cancel();
            return false;
        }
        self.last = Some(draft);
        self.phase = Phase::Ready;
        true
    }

    /// A mismatch consumes this session's right to insert too. Never refocus or retry.
    pub fn take_delivery(
        &mut self,
        id: SessionId,
        current: Option<&TargetSnapshot>,
    ) -> Option<String> {
        if id != self.seq || self.phase != Phase::Ready {
            return None;
        }
        if !self
            .target
            .take()
            .zip(current)
            .is_some_and(|(a, b)| a.same_field(b))
        {
            self.phase = Phase::Recoverable;
            return None;
        }
        self.phase = Phase::Attempted;
        self.last.as_ref().map(|d| d.text.clone())
    }

    pub fn report(&mut self, id: SessionId, result: Delivery) {
        if id == self.seq && self.phase == Phase::Attempted {
            self.phase = match result {
                Delivery::Submitted => Phase::Delivered,
                Delivery::Uncertain => Phase::Recoverable,
            };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn field(i: i32) -> TargetSnapshot {
        TargetSnapshot {
            window: 42,
            pid: 5,
            field: vec![i],
            app: "browser".into(),
            role: "edit".into(),
            safe: true,
        }
    }
    fn draft() -> Draft {
        Draft {
            raw: "दो tests, not three".into(),
            text: "दो tests, not three.".into(),
        }
    }
    fn finished() -> (Session, SessionId) {
        let mut s = Session::default();
        let id = s.begin(field(1)).unwrap();
        assert!(s.stop(id));
        assert!(s.complete(id, draft()));
        (s, id)
    }
    #[test]
    fn only_once_even_when_uncertain() {
        let (mut s, id) = finished();
        assert!(s.take_delivery(id, Some(&field(1))).is_some());
        s.report(id, Delivery::Uncertain);
        assert!(s.take_delivery(id, Some(&field(1))).is_none());
        assert_eq!(s.phase(), Phase::Recoverable);
    }
    #[test]
    fn changed_field_never_replays_even_when_focus_returns() {
        let (mut s, id) = finished();
        assert!(s.take_delivery(id, Some(&field(2))).is_none());
        assert!(s.take_delivery(id, Some(&field(1))).is_none());
        assert_eq!(s.last.unwrap().raw, "दो tests, not three");
    }
    #[test]
    fn stale_results_cannot_complete_next_session() {
        let mut s = Session::default();
        let id = s.begin(field(1)).unwrap();
        s.stop(id);
        s.cancel();
        let next = s.begin(field(1)).unwrap();
        s.stop(next);
        assert!(!s.complete(id, draft()));
        assert!(s.complete(next, draft()));
        s.discard();
        assert!(s.last.is_none());
    }
    #[test]
    fn missing_identity_and_password_block_activation() {
        let mut s = Session::default();
        let mut t = field(1);
        t.safe = false;
        assert!(s.begin(t.clone()).is_none());
        t.safe = true;
        t.field.clear();
        assert!(s.begin(t).is_none());
    }
    #[test]
    fn silence_never_inserts_an_old_draft() {
        let (mut s, id) = finished();
        s.take_delivery(id, Some(&field(1)));
        s.report(id, Delivery::Submitted);
        let next = s.begin(field(1)).unwrap();
        s.stop(next);
        assert!(!s.complete(
            next,
            Draft {
                raw: String::new(),
                text: "hallucination".into()
            }
        ));
        assert!(s.take_delivery(next, Some(&field(1))).is_none());
    }
}
