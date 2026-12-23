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

    pub(super) fn paired(&mut self, events: &[egui::Event]) -> bool {
        // A button event may never reach the window across a focus
        // change. Discard both the current grab and any unmatched counts.
        if events
            .iter()
            .any(|e| matches!(e, egui::Event::WindowFocused(false)))
        {
            *self = Self::default();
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

        // The queues can disagree for several frames. Discard the batch
        // that restores balance too, since its press may already be stale.
        let aligned = self.lead == 0;
        self.lead += std::mem::take(&mut self.observed) as isize - reported as isize;
        aligned && self.lead == 0
    }
}

#[test]
fn same_position_repress_in_the_next_batch_does_not_match_an_older_press() {
    let mut presses = Presses::default();
    presses.observe(); // A, before winit reports it
    assert!(!presses.paired(&[]));
    presses.observe(); // B, while winit reports A
    assert!(!presses.paired(&[down()]));
    assert!(!presses.paired(&[down()])); // winit catches up with B
    presses.observe();
    assert!(presses.paired(&[down()])); // C reaches both observers together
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
    assert!(!presses.paired(&[
        touch(egui::TouchPhase::Start),
        egui::Event::PointerMoved(egui::Pos2::ZERO),
        down()
    ]));
    presses.paired(&[
        touch(egui::TouchPhase::End),
        egui::Event::PointerButton {
            pos: egui::Pos2::ZERO,
            pressed: false,
            button: egui::PointerButton::Primary,
            modifiers: Default::default(),
        },
        egui::Event::PointerGone,
    ]);
    presses.observe();
    assert!(presses.paired(&[down()]));
}

#[test]
fn losing_focus_discards_an_unmatched_press() {
    let mut presses = Presses::default();
    presses.observe();
    assert!(!presses.paired(&[]));
    assert!(!presses.paired(&[egui::Event::WindowFocused(false)]));
    presses.observe();
    assert!(presses.paired(&[egui::Event::WindowFocused(true), down()]));
}
