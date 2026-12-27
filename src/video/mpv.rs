//! A single worker owns the libmpv 2 core, software renderer and borrowed descriptor.
#[cfg(any(target_os = "macos", feature = "video"))]
mod library;
#[cfg(any(target_os = "macos", feature = "video"))]
pub use library::Player;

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
