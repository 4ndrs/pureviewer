use eframe::egui;

#[derive(Default)]
pub(super) struct Presses {
    observed: usize,
    lead: isize,
}

impl Presses {
    pub(super) fn observe(&mut self) {
        self.observed += 1;
    }

    pub(super) fn unmatched(&self) -> bool {
        self.lead != 0
    }

    pub(super) fn paired(&mut self, events: &[egui::Event], idle: bool) -> bool {
        let reported = events
            .iter()
            .filter(|e| {
                matches!(
                    e,
                    egui::Event::PointerButton {
                        pressed: true,
                        button: egui::PointerButton::Primary,
                        ..
                    }
                )
            })
            .count();

        // A focus change can lose old events, but a native press observed
        // in this batch may still arrive through winit after refocus.
        // Keep it unmatched so a re-press cannot donate its serial.
        if events
            .iter()
            .any(|e| matches!(e, egui::Event::WindowFocused(false)))
        {
            let observed = std::mem::take(&mut self.observed);
            // Window presses first account for any earlier native presses.
            let new_reports = reported.saturating_sub(self.lead.max(0) as usize);
            self.lead = observed.saturating_sub(new_reports) as isize;
            return false;
        }
        // egui-winit synthesizes a primary press for the first touch.
        // A mixed touch/mouse batch has no unambiguous drag origin.
        if events
            .iter()
            .any(|e| matches!(e, egui::Event::Touch { .. }))
        {
            self.observed = 0;
            return false;
        }
        // The queues can disagree for several frames. Discard the batch
        // that restores balance too, since its press may already be stale.
        let aligned = self.lead == 0;
        if !aligned
            && idle
            && self.observed == 0
            && !events.iter().any(|e| {
                matches!(
                    e,
                    egui::Event::PointerButton {
                        button: egui::PointerButton::Primary,
                        ..
                    }
                )
            })
        {
            // Both queues have crossed a redraw without a held button or
            // another press. Forget events that never reached this window,
            // but never use this batch to start a drag.
            self.lead = 0;
            return false;
        }
        self.lead += std::mem::take(&mut self.observed) as isize - reported as isize;
        aligned && self.lead == 0
    }
}

#[test]
fn same_position_repress_in_the_next_batch_does_not_match_an_older_press() {
    let mut presses = Presses::default();
    presses.observe(); // A, before winit reports it
    assert!(!presses.paired(&[], false));
    presses.observe(); // B, while winit reports A
    assert!(!presses.paired(&[down()], false));
    assert!(!presses.paired(&[down()], false)); // winit catches up with B
    presses.observe();
    assert!(presses.paired(&[down()], false)); // C reaches both observers together
}

#[cfg(test)]
fn down() -> egui::Event {
    egui::Event::PointerButton {
        pos: egui::Pos2::ZERO,
        button: egui::PointerButton::Primary,
        pressed: true,
        modifiers: Default::default(),
    }
}

#[test]
fn touch_tap_does_not_disable_the_next_mouse_drag() {
    let mut presses = Presses::default();
    let touch = |phase| egui::Event::Touch {
        device_id: egui::TouchDeviceId(1),
        id: egui::TouchId(1),
        phase,
        pos: egui::Pos2::ZERO,
        force: None,
    };
    assert!(!presses.paired(
        &[
            touch(egui::TouchPhase::Start),
            egui::Event::PointerMoved(egui::Pos2::ZERO),
            down()
        ],
        false
    ));
    presses.paired(
        &[
            touch(egui::TouchPhase::End),
            egui::Event::PointerButton {
                pos: egui::Pos2::ZERO,
                pressed: false,
                button: egui::PointerButton::Primary,
                modifiers: Default::default(),
            },
            egui::Event::PointerGone,
        ],
        false,
    );
    presses.observe();
    assert!(presses.paired(&[down()], false));
}

#[test]
fn losing_focus_discards_an_unmatched_press() {
    let mut presses = Presses::default();
    presses.observe();
    assert!(!presses.paired(&[], false));
    assert!(!presses.paired(&[egui::Event::WindowFocused(false)], false));
    presses.observe();
    assert!(presses.paired(&[egui::Event::WindowFocused(true), down()], false));
}

#[cfg(test)]
fn up() -> egui::Event {
    egui::Event::PointerButton {
        pos: egui::Pos2::ZERO,
        button: egui::PointerButton::Primary,
        pressed: false,
        modifiers: Default::default(),
    }
}

#[test]
fn a_press_split_across_focus_loss_does_not_disable_future_drags() {
    let mut presses = Presses::default();
    presses.observe();
    assert!(!presses.paired(&[egui::Event::WindowFocused(false)], false));
    assert!(!presses.paired(&[egui::Event::WindowFocused(true), down()], false));
    presses.paired(&[up()], false);
    presses.paired(&[], true);
    presses.observe();
    assert!(presses.paired(&[down()], false));
}

#[test]
fn a_missing_window_press_does_not_disable_future_drags() {
    let mut presses = Presses::default();
    presses.observe();
    assert!(!presses.paired(&[], false));
    presses.paired(&[up()], false);
    presses.paired(&[], true);
    presses.observe();
    assert!(presses.paired(&[down()], false));
}

#[test]
fn a_delayed_release_cannot_pair_a_new_serial_with_an_older_press() {
    let mut presses = Presses::default();
    presses.observe(); // A and B have both finished on the native queue.
    presses.observe();
    assert!(!presses.paired(&[down()], false)); // winit reports A
    assert!(!presses.paired(&[up()], true)); // release A
    assert!(!presses.paired(&[], false)); // another pass on the same frame
    presses.observe(); // C at the same position while winit reports B
    assert!(!presses.paired(&[down()], false));
    assert!(!presses.paired(&[up(), down()], false)); // winit catches up
}

#[test]
fn a_press_seen_during_focus_loss_cannot_use_the_next_press_serial() {
    let mut presses = Presses::default();
    presses.observe(); // A reaches the observer while winit reports focus loss.
    assert!(!presses.paired(&[egui::Event::WindowFocused(false)], false));
    presses.observe(); // A was released and B is down at the same position.
    assert!(!presses.paired(&[egui::Event::WindowFocused(true), down()], false));
    assert!(!presses.paired(&[up(), down()], false)); // winit catches up
    presses.paired(&[up()], false);
    presses.paired(&[], true);
    presses.observe();
    assert!(presses.paired(&[down()], false));
}

#[test]
fn a_press_reported_by_both_queues_at_focus_loss_does_not_block_refocus() {
    let mut presses = Presses::default();
    presses.observe();
    assert!(!presses.paired(&[down(), egui::Event::WindowFocused(false)], false));
    presses.observe();
    assert!(presses.paired(&[egui::Event::WindowFocused(true), down()], false));
}

#[test]
fn catching_up_at_focus_loss_does_not_consume_a_new_native_press() {
    let mut presses = Presses::default();
    presses.observe(); // A
    assert!(!presses.paired(&[], false));
    presses.observe(); // B while winit reports A
    assert!(!presses.paired(&[down(), up(), egui::Event::WindowFocused(false)], false));
    presses.observe(); // C while winit reports B
    assert!(!presses.paired(&[egui::Event::WindowFocused(true), down()], false));
}
