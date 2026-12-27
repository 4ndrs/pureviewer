//! AVFoundation queues about 1.5 s of already-scaled samples. A zero-distance
//! exact seek drops that queue while retaining mpv's software gain. Device-level
//! controls are never appropriate because some drivers change system settings.
use std::time::{Duration, Instant};

#[derive(Default)]
pub(super) struct Audio {
    avfoundation: bool,
    audible: bool,
    due: Option<Instant>,
}

impl Audio {
    pub(super) fn output(&mut self, driver: Option<&[u8]>, now: Instant) {
        self.avfoundation = driver == Some(b"avfoundation");
        // The first unmute reply can precede the output observation.
        self.due = (self.avfoundation && self.audible).then_some(now);
    }

    pub(super) fn sound(&mut self, on: bool, now: Instant) {
        self.audible = on;
        self.due = self.avfoundation.then_some(now);
    }

    pub(super) fn volume(&mut self, now: Instant) {
        if self.avfoundation && self.audible {
            // Let the slider settle instead of restarting decoders on each pixel.
            self.due = Some(now + Duration::from_millis(80));
        }
    }

    pub(super) fn seek(&mut self) {
        self.due = None;
    }

    pub(super) fn refresh(&mut self, playing: bool, now: Instant) -> bool {
        if playing && self.due.is_some_and(|due| now >= due) {
            self.due = None;
            return true;
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_avfoundation_needs_a_refresh_after_software_gain_changes() {
        let now = Instant::now();
        for output in [
            None,
            Some(b"coreaudio".as_slice()),
            Some(b"null"),
            Some(b"avfoundation"),
        ] {
            let mut audio = Audio::default();
            audio.output(output, now);
            audio.volume(now);
            assert!(!audio.refresh(true, now + Duration::from_secs(1)));
            for on in [true, false] {
                audio.sound(on, now);
                assert_eq!(audio.refresh(true, now), output == Some(b"avfoundation"));
                assert!(!audio.refresh(true, now));
            }
        }
    }

    #[test]
    fn a_volume_drag_refreshes_once_and_a_user_seek_replaces_the_refresh() {
        let mut audio = Audio::default();
        let now = Instant::now();
        audio.sound(true, now);
        audio.output(Some(b"avfoundation"), now);
        assert!(audio.refresh(true, now));
        for n in 1..=8 {
            let moved = now + Duration::from_millis(30 * n);
            audio.volume(moved);
            assert!(!audio.refresh(true, moved));
        }
        let later = now + Duration::from_millis(400);
        assert!(!audio.refresh(false, later));
        assert!(audio.refresh(true, later));
        audio.sound(false, later);
        audio.seek();
        assert!(!audio.refresh(true, later));
    }
}
