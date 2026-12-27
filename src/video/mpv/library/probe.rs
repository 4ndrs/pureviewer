use std::fs::File;

// Full Matroska probing also builds a seek index for files without cues.
// Bound the extra startup I/O and avoid scanning unknown or network mounts.
pub(super) fn full(file: &File) -> bool {
    file.metadata()
        .is_ok_and(|m| m.is_file() && m.len() <= 96 * 1024 * 1024)
        && local(file)
}

#[cfg(any(target_os = "macos", target_os = "linux"))]
fn local(file: &File) -> bool {
    use std::{mem::MaybeUninit, os::fd::AsRawFd};
    let mut fs = MaybeUninit::uninit();
    // SAFETY: the borrowed descriptor remains open, and fstatfs initializes
    // the output structure on success. Never resolve a second path.
    let fs = unsafe {
        if libc::fstatfs(file.as_raw_fd(), fs.as_mut_ptr()) != 0 {
            return false;
        }
        fs.assume_init()
    };
    #[cfg(target_os = "macos")]
    {
        fs.f_flags & libc::MNT_LOCAL as u32 != 0
    }
    #[cfg(target_os = "linux")]
    {
        // statfs.f_type can be signed (glibc) or unsigned (musl).
        // Linux filesystem magic numbers use the low 32 bits.
        linux_local(fs.f_type as u32)
    }
}

#[cfg(target_os = "linux")]
fn linux_local(magic: u32) -> bool {
    [
        libc::EXT4_SUPER_MAGIC as u32,
        libc::BTRFS_SUPER_MAGIC as u32,
        libc::XFS_SUPER_MAGIC as u32,
        libc::TMPFS_MAGIC as u32,
    ]
    .contains(&magic)
}

#[cfg(not(any(target_os = "macos", target_os = "linux")))]
fn local(_: &File) -> bool {
    false
}

#[cfg(target_os = "macos")]
#[test]
fn full_probe_is_limited_to_small_local_regular_files() {
    let file = tempfile::tempfile_in("/private/tmp").unwrap();
    file.set_len(96 * 1024 * 1024).unwrap();
    assert!(full(&file));
    file.set_len(96 * 1024 * 1024 + 1).unwrap();
    assert!(!full(&file));
    assert!(!full(&File::open("/dev/null").unwrap()));
}

#[cfg(target_os = "linux")]
#[test]
fn linux_full_probe_accepts_known_local_filesystems_and_skips_nfs() {
    assert!(linux_local(0xef53)); // ext2/3/4
    assert!(linux_local(0x9123_683e)); // Btrfs, high bit set
    assert!(linux_local(0x5846_5342)); // XFS
    assert!(linux_local(0x0102_1994)); // tmpfs
    assert!(!linux_local(0x6969)); // NFS
    assert!(!linux_local(0));
}
