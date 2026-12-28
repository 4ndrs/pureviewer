use std::{
    ffi::CStr,
    time::{Duration, Instant},
};

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Change {
    Sound(bool),
    Volume(u8),
    Pause(bool),
    Renderer(u8),
}

impl Change {
    pub(super) fn property(self) -> (&'static CStr, String) {
        match self {
            Self::Sound(on) => (c"mute", if on { "no" } else { "yes" }.into()),
            Self::Volume(amount) => (c"volume", amount.to_string()),
            Self::Pause(on) => (c"pause", if on { "yes" } else { "no" }.into()),
            // Match mpv's cubic software gain with AVFoundation's linear volume.
            Self::Renderer(amount) => (
                c"ao-volume",
                (f64::from(amount).powi(3) / 10_000.).to_string(),
            ),
        }
    }
}

#[derive(Default)]
enum Output {
    #[default]
    Software,
    Waiting(Option<Instant>),
    AvFoundation(Option<u8>),
}

struct Settings {
    sound: bool,
    volume: u8,
    paused: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            sound: false,
            volume: 100,
            paused: false,
        }
    }
}

#[derive(Default)]
pub(super) struct Changes {
    target: Settings,
    applied: Settings,
    sent: Option<Change>,
    output: Output,
    recovering: bool,
    pub(super) reassert_pause: bool,
}

impl Changes {
    pub(super) fn pin(&mut self, drivers: &[u8], mut option: impl FnMut(&CStr, &CStr) -> bool) {
        // mpv accepts unknown AO names. A trailing comma also enables fallback
        // to drivers whose ao-volume controls the device, so never allow it.
        if drivers
            .split(|b| *b == b',')
            .any(|name| name == b"avfoundation")
            && option(c"audio-fallback-to-null", c"no")
            && option(c"pause", c"yes")
        {
            // Resume through the regular property queue even if pinning fails.
            self.applied.paused = true;
            if option(c"gapless-audio", c"yes") {
                if option(c"ao", c"avfoundation") {
                    self.output = Output::Waiting(None);
                } else {
                    option(c"gapless-audio", c"weak");
                }
            }
        }
    }

    pub(super) fn output(&mut self, driver: Option<&[u8]>) {
        if !matches!(self.output, Output::Software) {
            match driver {
                Some(b"avfoundation") => self.output = Output::AvFoundation(None),
                Some(_) => self.output = Output::Software,
                None if matches!(self.output, Output::AvFoundation(_)) => {
                    self.output = Output::Waiting(None);
                }
                None => {}
            }
        }
    }

    pub(super) fn poll(&mut self, silent: bool, loaded: bool, now: Instant) {
        if let Output::Waiting(start) = &mut self.output
            && (silent
                || (loaded
                    && now.duration_since(*start.get_or_insert(now)) >= Duration::from_secs(1)))
        {
            self.output = Output::Software;
        }
    }

    pub(super) fn reconfigure(&mut self) {
        if let Output::AvFoundation(level) = &mut self.output {
            *level = None;
        }
    }

    // A renderer can disappear between AUDIO_RECONFIG and a property reply.
    // Re-arm the gate once under software mute. Unsupported initial controls
    // use normal software gain. Never unmute on repeated playback failures.
    pub(super) fn recover(&mut self) -> bool {
        if self.recovering || !matches!(self.sent, Some(Change::Renderer(_))) {
            return false;
        }
        self.sent = None;
        if !self.applied.sound {
            self.output = Output::Software;
        } else {
            self.recovering = true;
            self.reconfigure();
        }
        true
    }

    pub(super) fn request(&mut self, value: Change) {
        match value {
            Change::Sound(on) => self.target.sound = on,
            Change::Volume(level) => self.target.volume = level.min(100),
            Change::Pause(on) => self.target.paused = on,
            Change::Renderer(_) => unreachable!(),
        }
    }

    pub(super) fn next_ready(&mut self) -> Option<Change> {
        if self.sent.is_some() {
            return None;
        }
        let target = &self.target;
        let applied = &self.applied;
        self.sent = match &mut self.output {
            Output::Waiting(_) if applied.sound => Some(Change::Sound(false)),
            Output::Waiting(_) => return None,
            Output::AvFoundation(None) if self.recovering && applied.sound => {
                Some(Change::Sound(false))
            }
            Output::AvFoundation(level) => {
                let desired = if applied.sound && target.sound {
                    target.volume
                } else {
                    0
                };
                if *level != Some(desired) {
                    *level = Some(desired);
                    Some(Change::Renderer(desired))
                } else if !applied.sound {
                    Some(Change::Sound(true))
                } else {
                    self.recovering = false;
                    None
                }
            }
            Output::Software if applied.sound && !target.sound => Some(Change::Sound(false)),
            Output::Software if applied.volume != target.volume => {
                Some(Change::Volume(target.volume))
            }
            Output::Software if !applied.sound && target.sound => Some(Change::Sound(true)),
            Output::Software => None,
        }
        .or_else(|| {
            (self.reassert_pause || applied.paused != target.paused)
                .then_some(Change::Pause(target.paused))
        });
        self.sent
    }

    pub(super) fn paused(&self) -> bool {
        !self.reassert_pause
            && self.applied.paused
            && !matches!(self.sent, Some(Change::Pause(false)))
    }

    pub(super) fn complete(&mut self) -> Option<Change> {
        let sent = self.sent.take()?;
        match sent {
            Change::Sound(on) => self.applied.sound = on,
            Change::Volume(level) => self.applied.volume = level,
            Change::Pause(on) => {
                self.applied.paused = on;
                self.reassert_pause = false;
            }
            Change::Renderer(_) => {}
        }
        Some(sent)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn next(c: &mut Changes) -> Option<(&'static CStr, String)> {
        let cmd = c.next_ready()?;
        assert_eq!(c.next_ready(), None);
        c.complete();
        Some(cmd.property())
    }

    #[test]
    fn renderer_starts_silent_then_applies_cubic_gain_without_seeking() {
        let mut c = Changes::default();
        c.pin(b"null,avfoundation", |_, _| true);
        c.request(Change::Volume(50));
        assert_eq!(next(&mut c), None);
        c.output(Some(b"avfoundation"));
        assert_eq!(next(&mut c), Some((c"ao-volume", "0".into())));
        assert_eq!(next(&mut c), Some((c"mute", "no".into())));
        assert_eq!(next(&mut c), Some((c"pause", "no".into())));
        assert_eq!(next(&mut c), None);
        c.request(Change::Sound(true));
        assert_eq!(next(&mut c), Some((c"ao-volume", "12.5".into())));
        c.request(Change::Sound(false));
        assert_eq!(next(&mut c), Some((c"ao-volume", "0".into())));
        assert_eq!(next(&mut c), None);
    }

    #[test]
    fn silent_or_unidentified_audio_never_stalls_playback_or_overrides_pause() {
        for silent in [true, false] {
            let mut c = Changes::default();
            c.pin(b"null,avfoundation", |_, _| true);
            c.request(Change::Pause(true));
            c.poll(false, true, Instant::now());
            c.poll(
                silent,
                true,
                Instant::now()
                    + if silent {
                        Duration::ZERO
                    } else {
                        Duration::from_secs(2)
                    },
            );
            assert_eq!(next(&mut c), None);
            c.request(Change::Pause(false));
            assert_eq!(next(&mut c), Some((c"pause", "no".into())));
            c.output(Some(b"avfoundation"));
            c.request(Change::Sound(true));
            assert_eq!(next(&mut c), Some((c"mute", "no".into())));
        }
    }

    #[test]
    fn new_renderer_reapplies_the_latest_gain_even_during_an_outstanding_write() {
        let mut c = Changes::default();
        c.pin(b"null,avfoundation", |_, _| true);
        c.output(Some(b"avfoundation"));
        assert_eq!(c.next_ready(), Some(Change::Renderer(0)));
        c.reconfigure();
        c.complete();
        assert_eq!(next(&mut c), Some((c"ao-volume", "0".into())));
        assert_eq!(next(&mut c), Some((c"mute", "no".into())));
        assert_eq!(next(&mut c), Some((c"pause", "no".into())));
        c.request(Change::Sound(true));
        assert_eq!(c.next_ready(), Some(Change::Renderer(100)));
        for amount in 30..=80 {
            c.request(Change::Volume(amount));
        }
        c.complete();
        assert_eq!(next(&mut c), Some((c"ao-volume", "51.2".into())));
        c.reconfigure();
        assert_eq!(next(&mut c), Some((c"ao-volume", "51.2".into())));
        assert_eq!(next(&mut c), None);
    }

    #[test]
    fn only_a_failed_initial_gate_can_fall_back_to_software() {
        let mut c = Changes::default();
        c.pin(b"null,avfoundation", |_, _| true);
        c.output(Some(b"avfoundation"));
        c.request(Change::Volume(25));
        assert_eq!(c.next_ready(), Some(Change::Renderer(0)));
        assert!(c.recover());
        c.request(Change::Sound(true));
        assert_eq!(next(&mut c), Some((c"volume", "25".into())));
        assert_eq!(next(&mut c), Some((c"mute", "no".into())));
        assert_eq!(next(&mut c), Some((c"pause", "no".into())));
        let mut c = Changes::default();
        c.pin(b"null,avfoundation", |_, _| true);
        c.output(Some(b"avfoundation"));
        while next(&mut c).is_some() {}
        c.request(Change::Sound(true));
        assert_eq!(c.next_ready(), Some(Change::Renderer(100)));
        assert!(c.recover());
        assert_eq!(next(&mut c), Some((c"mute", "yes".into())));
        assert_eq!(next(&mut c), Some((c"ao-volume", "0".into())));
        assert_eq!(next(&mut c), Some((c"mute", "no".into())));
        assert_eq!(c.next_ready(), Some(Change::Renderer(100)));
        assert!(!c.recover());
    }

    #[test]
    fn only_a_confirmed_exclusive_driver_can_receive_renderer_commands() {
        for (drivers, reject, observed) in [
            ("", "", "avfoundation"),
            ("notavfoundation,null", "", "avfoundation"),
            ("avfoundation,null", "ao", "avfoundation"),
            ("avfoundation,null", "gapless-audio", "avfoundation"),
            (
                "avfoundation,null",
                "audio-fallback-to-null",
                "avfoundation",
            ),
            ("avfoundation,null", "pause", "avfoundation"),
            ("avfoundation,null", "", "coreaudio"),
            ("avfoundation,null", "", "null"),
        ] {
            let mut c = Changes::default();
            c.pin(drivers.as_bytes(), |name, value| {
                if name == c"ao" {
                    assert_eq!(value, c"avfoundation");
                }
                name.to_bytes() != reject.as_bytes()
            });
            c.output(Some(observed.as_bytes()));
            c.request(Change::Sound(true));
            assert_eq!(next(&mut c), Some((c"mute", "no".into())));
        }
    }

    #[test]
    fn a_slow_open_does_not_consume_the_output_detection_timeout() {
        let mut c = Changes::default();
        c.pin(b"avfoundation", |_, _| true);
        let later = Instant::now() + Duration::from_secs(5);
        c.poll(false, false, later);
        c.poll(false, true, later);
        assert_eq!(next(&mut c), None);
        c.output(Some(b"avfoundation"));
        assert_eq!(next(&mut c), Some((c"ao-volume", "0".into())));
    }

    #[test]
    fn losing_the_renderer_during_reconfiguration_returns_to_software_mute() {
        let mut c = Changes::default();
        c.pin(b"avfoundation", |_, _| true);
        c.output(Some(b"avfoundation"));
        while next(&mut c).is_some() {}
        c.reconfigure();
        assert_eq!(
            c.next_ready().unwrap().property(),
            (c"ao-volume", "0".into())
        );
        assert!(c.recover());
        assert_eq!(next(&mut c), Some((c"mute", "yes".into())));
        assert_eq!(next(&mut c), Some((c"ao-volume", "0".into())));
    }

    #[test]
    fn a_rejected_retry_stays_muted_even_when_sound_is_requested() {
        let mut c = Changes::default();
        c.pin(b"avfoundation", |_, _| true);
        c.output(Some(b"avfoundation"));
        assert_eq!(next(&mut c), Some((c"ao-volume", "0".into())));
        assert_eq!(next(&mut c), Some((c"mute", "no".into())));
        assert_eq!(next(&mut c), Some((c"pause", "no".into())));
        c.request(Change::Sound(true));
        assert_eq!(c.next_ready(), Some(Change::Renderer(100)));
        assert!(c.recover());
        assert_eq!(next(&mut c), Some((c"mute", "yes".into())));
        assert_eq!(c.next_ready(), Some(Change::Renderer(0)));
        assert!(!c.recover());
        assert_eq!(next(&mut c), None);
    }
}
