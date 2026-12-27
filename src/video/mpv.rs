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
        pub fn seek_to(&self, _: f64) -> Result<()> {
            Err(DISABLED)
        }
        pub fn seek(&self, _: bool) -> Result<()> {
            Err(DISABLED)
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
