//! A single worker owns the libmpv 2 core, software renderer and borrowed descriptor.
#[cfg(any(target_os = "macos", feature = "video"))]
mod library;
#[cfg(any(target_os = "macos", feature = "video"))]
pub use library::Player;

// One RGBA render surface stays within 64 MiB, even on 32-bit targets.
pub const MAX_SIDE: usize = 4096;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Track {
    pub id: i64,
    pub language: Option<String>,
    pub title: Option<String>,
    pub selected: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Tracks {
    pub audio: Vec<Track>,
    pub subtitles: Vec<Track>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Selection {
    Audio(i64),
    Subtitle(Option<i64>),
    ToggleSubtitles,
}

#[cfg(not(any(target_os = "macos", feature = "video")))]
#[test]
fn build_without_video_refuses_to_start_a_player() {
    let file = std::fs::File::open("/dev/null").unwrap();
    assert!(matches!(
        Player::new(file, "mp4", false),
        Err("Built without video support")
    ));
}

#[cfg(not(any(target_os = "macos", feature = "video")))]
pub use disabled::Player;

#[cfg(not(any(target_os = "macos", feature = "video")))]
mod disabled {
    type Result<T> = std::result::Result<T, &'static str>;
    const DISABLED: &str = "Built without video support";
    pub struct Player {
        pub dimensions: [usize; 2],
        pub timing: [Option<f64>; 2],
        pub buffered_until: Option<f64>,
        pub has_audio: Option<bool>,
    }
    impl Player {
        pub fn new(_: std::fs::File, _: &str, _: bool) -> Result<Self> {
            Err(DISABLED)
        }
        pub fn take_tracks(&mut self) -> Option<super::Tracks> {
            None
        }
        pub fn take_track_failure(&mut self) -> bool {
            false
        }
        pub fn select_track(&mut self, _: super::Selection) -> Result<()> {
            Err(DISABLED)
        }
        pub fn pause(&mut self, _: bool) -> Result<()> {
            Err(DISABLED)
        }
        pub fn set_sound(&self, _: bool) -> Result<()> {
            Err(DISABLED)
        }
        pub fn set_volume(&self, _: u8) -> Result<()> {
            Err(DISABLED)
        }
        pub fn seek_to(&mut self, _: f64) -> Result<()> {
            Err(DISABLED)
        }
        pub fn ready_to_step(&self) -> bool {
            false
        }
        pub fn step_frame(&mut self, _: crate::animation::Direction) -> Result<()> {
            Err(DISABLED)
        }
        pub fn can_seek(&self) -> bool {
            false
        }
        pub fn seek_settled(&mut self, _: std::time::Duration) -> bool {
            true
        }
        pub fn frame(&mut self, _: usize) -> Result<Option<image::RgbaImage>> {
            Err(DISABLED)
        }
    }
}

#[cfg(any(target_os = "macos", feature = "video"))]
#[test]
#[ignore = "requires a compatible libmpv"]
fn video_rejects_a_truncated_movie_without_waiting_for_a_frame() {
    use std::io::Write;
    let mut file = tempfile::tempfile().unwrap();
    file.write_all(b"\0\0\0\x18ftypisom").unwrap();
    std::io::Seek::rewind(&mut file).unwrap();
    let mut player = Player::new(file, "mp4", true).unwrap();
    let start = std::time::Instant::now();
    loop {
        match player.frame(96) {
            Err("Unsupported or corrupt video") => break,
            Ok(None) if start.elapsed().as_secs() < 5 => (),
            _ => panic!("expected a decode error for truncated MP4"),
        }
    }
}

#[cfg(any(target_os = "macos", feature = "video"))]
#[test]
#[ignore = "requires libmpv and silent bars.webm and audible tone.mkv under PUREVIEWER_TEST_CLIPS"]
fn video_reports_the_selected_audio_track_even_while_muted() {
    let dir = std::path::PathBuf::from(std::env::var_os("PUREVIEWER_TEST_CLIPS").unwrap());
    for (name, format, audible) in [("bars.webm", "webm", false), ("tone.mkv", "mkv", true)] {
        let file = std::fs::File::open(dir.join(name)).unwrap();
        let mut player = Player::new(file, format, false).unwrap();
        assert_eq!(player.has_audio, None);
        let start = std::time::Instant::now();
        while player.has_audio.is_none() && start.elapsed().as_secs() < 3 {
            player.frame(96).unwrap();
        }
        assert_eq!(player.has_audio, Some(audible), "{name}");
    }
}

#[cfg(any(target_os = "macos", feature = "video"))]
#[test]
#[ignore = "requires libmpv and a two-second FFmpeg bars.webm under PUREVIEWER_TEST_CLIPS"]
fn video_seek_uses_the_last_frame_when_the_segment_duration_is_stale() {
    use std::io::{Seek, Write};
    let dir = std::path::PathBuf::from(std::env::var_os("PUREVIEWER_TEST_CLIPS").unwrap());
    let mut bytes = std::fs::read(dir.join("bars.webm")).unwrap();
    // FFmpeg writes the Matroska Duration element as an eight-byte float in ms.
    let offset = bytes
        .windows(3)
        .position(|w| w == [0x44, 0x89, 0x88])
        .unwrap()
        + 3;
    bytes[offset..offset + 8].copy_from_slice(&120_000_f64.to_be_bytes());
    let mut file = tempfile::tempfile().unwrap();
    file.write_all(&bytes).unwrap();
    file.rewind().unwrap();

    let mut player = Player::new(file, "webm", false).unwrap();
    let start = std::time::Instant::now();
    loop {
        assert!(start.elapsed().as_secs() < 5, "no initial video frame");
        if player.frame(96).unwrap().is_some() && player.timing[1].is_some() {
            break;
        }
    }
    player.pause(true).unwrap();
    player.seek_to(player.timing[1].unwrap() * 0.5).unwrap();
    // A paused seek's frame and its position can arrive on separate polls.
    let mut rendered = false;
    while player.seeking()
        || !rendered
        || !player.timing[0].is_some_and(|p| (0.9..1.1).contains(&p))
    {
        assert!(
            start.elapsed().as_secs() < 5,
            "seek missed the midpoint: {:?}",
            player.timing
        );
        rendered |= player.frame(96).unwrap().is_some();
    }
}

#[cfg(any(target_os = "macos", feature = "video"))]
#[test]
#[ignore = "requires libmpv and synthetic bars.webm under PUREVIEWER_TEST_CLIPS"]
fn video_timed_out_seek_ignores_its_late_reply() {
    use std::time::{Duration, Instant};
    let dir = std::path::PathBuf::from(std::env::var_os("PUREVIEWER_TEST_CLIPS").unwrap());
    let file = std::fs::File::open(dir.join("bars.webm")).unwrap();
    let mut player = Player::new(file, "webm", false).unwrap();
    let start = Instant::now();
    while player.frame(96).unwrap().is_none() {
        assert!(start.elapsed() < Duration::from_secs(5));
    }
    player.pause(true).unwrap();
    player.seek_to(1.).unwrap();
    // Simulate the deadline before the worker polls the command reply.
    assert!(!player.can_seek());
    assert!(!player.seek_settled(Duration::from_secs(7)));
    assert!(player.seek_settled(Duration::from_secs(8)));
    assert!(player.can_seek());
    assert!(!player.seeking());
    while !player.timing[0].is_some_and(|p| (0.9..1.1).contains(&p)) {
        assert!(start.elapsed() < Duration::from_secs(5));
        player.frame(96).unwrap();
        assert!(!player.seeking(), "late seek reply blocked audio again");
    }
}

#[cfg(any(target_os = "macos", feature = "video"))]
#[test]
#[ignore = "requires libmpv and two-second bars.webm under PUREVIEWER_TEST_CLIPS"]
fn video_reports_the_buffer_end_during_playback_only() {
    let dir = std::path::PathBuf::from(std::env::var_os("PUREVIEWER_TEST_CLIPS").unwrap());
    for poster in [true, false] {
        let file = std::fs::File::open(dir.join("bars.webm")).unwrap();
        let mut player = Player::new(file, "webm", poster).unwrap();
        let start = std::time::Instant::now();
        let mut rendered = false;
        while !rendered || (!poster && player.buffered_until.is_none_or(|end| end < 1.5)) {
            assert!(start.elapsed().as_secs() < 5);
            rendered |= player.frame(96).unwrap().is_some();
        }
        if poster {
            assert_eq!(player.buffered_until, None);
        } else {
            assert!(player.buffered_until.unwrap() <= 2.);
            player.pause(true).unwrap();
            player.seek_to(1.).unwrap();
            assert_eq!(player.buffered_until, None);
            while player.buffered_until.is_none() {
                assert!(start.elapsed().as_secs() < 5);
                player.frame(96).unwrap();
            }
            assert!(!player.seeking());
            assert!(player.buffered_until.unwrap() > 1.);
        }
    }
}

#[cfg(any(target_os = "macos", feature = "video"))]
#[test]
#[ignore = "requires libmpv and a multilingual MKV at PUREVIEWER_TEST_TRACKS"]
fn video_embedded_tracks() {
    let path = std::env::var_os("PUREVIEWER_TEST_TRACKS")
        .expect("set PUREVIEWER_TEST_TRACKS to the multilingual MKV fixture");
    let mut player = Player::new(std::fs::File::open(path).unwrap(), "mkv", false).unwrap();
    let start = std::time::Instant::now();
    let tracks = loop {
        assert!(start.elapsed().as_secs() < 3, "missing embedded tracks");
        player.frame(320).unwrap();
        if let Some(tracks) = player.take_tracks()
            && tracks.audio.iter().any(|t| t.selected)
        {
            break tracks;
        }
    };
    assert_eq!(tracks.audio.len(), 2);
    assert_eq!(tracks.audio[0].language.as_deref(), Some("jpn"));
    assert_eq!(tracks.audio[1].language.as_deref(), Some("ita"));
    assert_eq!(tracks.subtitles.len(), 1);
    assert_eq!(tracks.subtitles[0].language.as_deref(), Some("eng"));
    assert!(!tracks.subtitles[0].selected);
    assert_eq!(player.take_tracks(), None);

    let second = tracks.audio.iter().find(|t| !t.selected).unwrap().id;

    while player.frame(640).unwrap().is_none() {
        assert!(start.elapsed().as_secs() < 5);
    }
    player.pause(true).unwrap();
    player.seek_to(1.).unwrap();
    assert!(player.select_track(Selection::Audio(-1)).is_err());
    assert!(player.select_track(Selection::Subtitle(Some(999))).is_err());
    assert!(player.seeking());
    while player.seeking() || !player.timing[0].is_some_and(|p| (0.9..1.1).contains(&p)) {
        assert!(start.elapsed().as_secs() < 5);
        player.frame(640).unwrap();
    }
    player.select_track(Selection::Audio(second)).unwrap();
    player.select_track(Selection::ToggleSubtitles).unwrap();
    assert_eq!(player.take_tracks(), None);
    let mut latest = tracks;
    for enabled in [true, false] {
        if !enabled {
            player.select_track(Selection::Subtitle(None)).unwrap();
        }
        let mut rendered = false;
        while !rendered
            || latest.subtitles[0].selected != enabled
            || !latest.audio.iter().any(|t| t.id == second && t.selected)
        {
            assert!(
                start.elapsed().as_secs() < 6,
                "caption {enabled}, rendered {rendered}, {latest:?}, {:?}",
                player.timing
            );
            if let Some(frame) = player.frame(640).unwrap() {
                // Normal libmpv placement reaches the bottom tenth of this
                // frame, which is black without the fixture's white caption.
                let caption = frame.rows().skip(324).flatten().any(|p| p[0] > 120);
                rendered = caption == enabled;
            }
            if let Some(tracks) = player.take_tracks() {
                latest = tracks;
            }
        }
        assert!(player.timing[0].is_some_and(|p| (0.9..1.1).contains(&p)));
    }
}

#[cfg(any(target_os = "macos", feature = "video"))]
#[test]
#[ignore = "requires libmpv and the two-subtitle MKV at PUREVIEWER_TEST_DEFAULT_TRACKS"]
fn video_embedded_tracks_default_once_and_toggle_while_paused() {
    let Some(path) = std::env::var_os("PUREVIEWER_TEST_DEFAULT_TRACKS") else {
        return;
    };
    let mut player = Player::new(std::fs::File::open(path).unwrap(), "mkv", false).unwrap();
    let start = std::time::Instant::now();
    let wait = |player: &mut Player, expected: Option<usize>, audio: Option<i64>| {
        let mut tracks = Tracks::default();
        loop {
            assert!(
                start.elapsed().as_secs() < 5,
                "expected {expected:?}, got {tracks:?}"
            );
            player.frame(320).unwrap();
            if let Some(update) = player.take_tracks() {
                tracks = update;
                if tracks.subtitles.len() == 2
                    && tracks.subtitles.iter().position(|s| s.selected) == expected
                    && audio.is_none_or(|id| tracks.audio.iter().any(|a| a.selected && a.id == id))
                {
                    return tracks;
                }
            }
        }
    };
    let initial = wait(&mut player, Some(1), None);
    player.pause(true).unwrap();
    player.select_track(Selection::Subtitle(None)).unwrap();
    wait(&mut player, None, None);
    let other = initial.audio.iter().find(|t| !t.selected).unwrap();
    player.select_track(Selection::Audio(other.id)).unwrap();
    wait(&mut player, None, Some(other.id));
    player.select_track(Selection::ToggleSubtitles).unwrap();
    wait(&mut player, Some(1), None);
    player
        .select_track(Selection::Subtitle(Some(initial.subtitles[0].id)))
        .unwrap();
    player.select_track(Selection::ToggleSubtitles).unwrap();
    player.select_track(Selection::ToggleSubtitles).unwrap();
    // The following audio change is serialized behind the two toggles.
    // Wait for that change to avoid mistaking a transient selection for the result.
    let original = initial.audio.iter().find(|t| t.selected).unwrap();
    player.select_track(Selection::Audio(original.id)).unwrap();
    wait(&mut player, Some(0), Some(original.id));
    player.select_track(Selection::ToggleSubtitles).unwrap();
    wait(&mut player, None, None);
}

#[cfg(any(target_os = "macos", feature = "video"))]
#[test]
#[ignore = "requires libmpv and synthetic tone.mkv under PUREVIEWER_TEST_CLIPS"]
fn video_interrupted_frame_step_reconfirms_pause_before_the_next_step() {
    use crate::animation::Direction;
    use std::time::{Duration, Instant};
    let dir = std::path::PathBuf::from(std::env::var_os("PUREVIEWER_TEST_CLIPS").unwrap());
    let file = std::fs::File::open(dir.join("tone.mkv")).unwrap();
    let mut player = Player::new(file, "mkv", false).unwrap();
    let start = Instant::now();
    while player.frame(96).unwrap().is_none() {
        assert!(start.elapsed() < Duration::from_secs(5));
    }
    player.pause(true).unwrap();
    while !player.ready_to_step() {
        assert!(start.elapsed() < Duration::from_secs(5));
        player.frame(96).unwrap();
    }
    player.step_frame(Direction::Forward).unwrap();
    assert!(player.seek_settled(Duration::from_secs(8)));
    assert!(
        !player.ready_to_step(),
        "pause needs a fresh acknowledgement"
    );
    while !player.ready_to_step() {
        assert!(start.elapsed() < Duration::from_secs(5));
        player.frame(96).unwrap();
    }
    player.step_frame(Direction::Forward).unwrap();
    while !player.seek_settled(start.elapsed()) {
        assert!(start.elapsed() < Duration::from_secs(5));
        player.frame(96).unwrap();
    }
    assert!(player.ready_to_step());
}
