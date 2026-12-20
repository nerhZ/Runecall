//! Generation-tracked async hotkey registrations.
//!
//! Wayland portal registrations can block for consent, so they run off the UI thread. A
//! generation token per target ensures a stale worker result never replaces a newer binding:
//! stale registrations are handed back to the caller for immediate unregistration.

use std::collections::HashMap;
use std::sync::Mutex;

use rune::ShortcutId;

use crate::model::HotkeyTarget;

/// Result of completing an async registration attempt.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RegistrationOutcome {
    /// The attempt is still current; `old_id` (if any) should be unregistered.
    Applied { old_id: Option<ShortcutId> },
    /// A newer request superseded this one; `discard_id` should be unregistered immediately.
    Stale { discard_id: ShortcutId },
}

#[derive(Default)]
struct Slot {
    generation: u64,
    active_id: Option<ShortcutId>,
}

impl Slot {
    fn next_generation(&mut self) -> u64 {
        self.generation = self.generation.wrapping_add(1);
        self.generation
    }
}

#[derive(Default)]
pub struct AsyncHotkeyTracker {
    slots: Mutex<HashMap<HotkeyTarget, Slot>>,
}

impl AsyncHotkeyTracker {
    /// Start a new async attempt while keeping any previous active registration in place until
    /// the new attempt succeeds.
    pub fn begin(&self, target: HotkeyTarget) -> u64 {
        let mut slots = self.slots.lock().unwrap_or_else(|e| e.into_inner());
        slots.entry(target).or_default().next_generation()
    }

    /// Cancel any pending attempt and return the active registration for unregistration.
    pub fn cancel(&self, target: HotkeyTarget) -> Option<ShortcutId> {
        let mut slots = self.slots.lock().unwrap_or_else(|e| e.into_inner());
        let slot = slots.entry(target).or_default();
        slot.next_generation();
        slot.active_id.take()
    }

    /// Record a successful registration. Stale attempts are returned for immediate cleanup.
    pub fn finish_success(
        &self,
        target: HotkeyTarget,
        generation: u64,
        new_id: ShortcutId,
    ) -> RegistrationOutcome {
        let mut slots = self.slots.lock().unwrap_or_else(|e| e.into_inner());
        let slot = slots.entry(target).or_default();
        if slot.generation == generation {
            RegistrationOutcome::Applied {
                old_id: slot.active_id.replace(new_id),
            }
        } else {
            RegistrationOutcome::Stale { discard_id: new_id }
        }
    }

    /// Record a failed registration. Returns true only if the failure belongs to the current
    /// attempt and should be surfaced to the user.
    pub fn finish_failure(&self, target: HotkeyTarget, generation: u64) -> bool {
        let slots = self.slots.lock().unwrap_or_else(|e| e.into_inner());
        slots
            .get(&target)
            .is_some_and(|slot| slot.generation == generation)
    }

    #[cfg(test)]
    fn active(&self, target: HotkeyTarget) -> Option<ShortcutId> {
        let slots = self.slots.lock().unwrap_or_else(|e| e.into_inner());
        slots.get(&target).and_then(|slot| slot.active_id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn applies_current_registration_and_replaces_previous() {
        let tracker = AsyncHotkeyTracker::default();
        let first = tracker.begin(HotkeyTarget::Main);
        assert_eq!(
            tracker.finish_success(HotkeyTarget::Main, first, ShortcutId(1)),
            RegistrationOutcome::Applied { old_id: None }
        );
        assert_eq!(tracker.active(HotkeyTarget::Main), Some(ShortcutId(1)));

        let second = tracker.begin(HotkeyTarget::Main);
        assert_eq!(
            tracker.finish_success(HotkeyTarget::Main, second, ShortcutId(2)),
            RegistrationOutcome::Applied {
                old_id: Some(ShortcutId(1))
            }
        );
        assert_eq!(tracker.active(HotkeyTarget::Main), Some(ShortcutId(2)));
    }

    #[test]
    fn stale_success_is_discarded_without_replacing_newer_binding() {
        let tracker = AsyncHotkeyTracker::default();
        let old_attempt = tracker.begin(HotkeyTarget::Main);
        let new_attempt = tracker.begin(HotkeyTarget::Main);

        assert_eq!(
            tracker.finish_success(HotkeyTarget::Main, new_attempt, ShortcutId(2)),
            RegistrationOutcome::Applied { old_id: None }
        );
        assert_eq!(
            tracker.finish_success(HotkeyTarget::Main, old_attempt, ShortcutId(1)),
            RegistrationOutcome::Stale {
                discard_id: ShortcutId(1)
            }
        );
        assert_eq!(tracker.active(HotkeyTarget::Main), Some(ShortcutId(2)));
    }

    #[test]
    fn cancel_invalidates_pending_attempt_and_returns_active_id() {
        let tracker = AsyncHotkeyTracker::default();
        let first = tracker.begin(HotkeyTarget::Clipboard);
        tracker.finish_success(HotkeyTarget::Clipboard, first, ShortcutId(3));

        let pending = tracker.begin(HotkeyTarget::Clipboard);
        assert_eq!(tracker.cancel(HotkeyTarget::Clipboard), Some(ShortcutId(3)));
        assert!(!tracker.finish_failure(HotkeyTarget::Clipboard, pending));
        assert_eq!(
            tracker.finish_success(HotkeyTarget::Clipboard, pending, ShortcutId(4)),
            RegistrationOutcome::Stale {
                discard_id: ShortcutId(4)
            }
        );
        assert_eq!(tracker.active(HotkeyTarget::Clipboard), None);
    }

    #[test]
    fn failures_only_surface_for_current_attempt_and_keep_old_binding() {
        let tracker = AsyncHotkeyTracker::default();
        let first = tracker.begin(HotkeyTarget::Main);
        tracker.finish_success(HotkeyTarget::Main, first, ShortcutId(7));

        let rebind = tracker.begin(HotkeyTarget::Main);
        assert!(tracker.finish_failure(HotkeyTarget::Main, rebind));
        assert_eq!(tracker.active(HotkeyTarget::Main), Some(ShortcutId(7)));

        let newer = tracker.begin(HotkeyTarget::Main);
        assert!(!tracker.finish_failure(HotkeyTarget::Main, rebind));
        assert!(tracker.finish_failure(HotkeyTarget::Main, newer));
        assert_eq!(tracker.active(HotkeyTarget::Main), Some(ShortcutId(7)));
    }

    #[test]
    fn tracks_entry_targets_independently() {
        let tracker = AsyncHotkeyTracker::default();
        let entry = HotkeyTarget::Entry("cmd:deploy".to_owned());
        let generation = tracker.begin(entry.clone());
        assert_eq!(
            tracker.finish_success(entry.clone(), generation, ShortcutId(9)),
            RegistrationOutcome::Applied { old_id: None }
        );
        assert_eq!(tracker.active(entry.clone()), Some(ShortcutId(9)));
        assert_eq!(tracker.active(HotkeyTarget::Main), None);
        assert_eq!(tracker.cancel(entry), Some(ShortcutId(9)));
    }
}
