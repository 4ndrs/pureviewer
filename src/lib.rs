// Cargo bundles the C JPEG adapter in this library. Keep its codec dependency
// here so single-pass linkers see the adapter before the MozJPEG archive.
use mozjpeg_sys as _;

pub mod preferences;
