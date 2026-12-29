#[path = "scripts/build-version.rs"]
mod build_version;

fn main() {
    build_version::main();
    println!("cargo:rustc-check-cfg=cfg(wayland_popup)");
    let mut jpeg = cc::Build::new();
    let include = std::env::var_os("DEP_JPEG_INCLUDE").expect("bundled JPEG headers");
    for path in std::env::split_paths(&include) {
        jpeg.include(path);
    }
    println!("cargo:rerun-if-changed=src/loading/reduced_jpeg.c");
    jpeg.file("src/loading/reduced_jpeg.c")
        .compile("pureviewer_reduced_jpeg");

    let mut build = cc::Build::new();
    let source = match std::env::var("CARGO_CFG_TARGET_OS").unwrap().as_str() {
        "macos" => {
            println!("cargo:rerun-if-changed=src/watch/fsevents.c");
            cc::Build::new()
                .file("src/watch/fsevents.c")
                .compile("folder_events");
            println!("cargo:rustc-link-lib=framework=CoreServices");
            println!("cargo:rerun-if-changed=src/finder.m");
            println!("cargo:rerun-if-changed=src/clipboard.m");
            cc::Build::new()
                .file("src/clipboard.m")
                .compile("clipboard");
            cc::Build::new().file("src/finder.m").compile("finder");
            println!("cargo:rerun-if-changed=src/edit_menu.m");
            cc::Build::new()
                .file("src/edit_menu.m")
                .flag("-fobjc-arc")
                .compile("edit_menu");
            println!("cargo:rerun-if-changed=src/color_editor/sampler.m");
            cc::Build::new()
                .file("src/color_editor/sampler.m")
                .flag("-fobjc-arc")
                .compile("color_sampler");
            println!("cargo:rerun-if-changed=src/file_drag.m");
            cc::Build::new()
                .file("src/file_drag.m")
                .flag("-fobjc-arc")
                .compile("file_drag");
            for framework in ["AppKit", "ImageIO", "CoreGraphics", "CoreFoundation"] {
                println!("cargo:rustc-link-lib=framework={framework}");
            }
            "src/loading/image_io.c"
        }
        "linux" => {
            if let Ok(cairo) = pkg_config::probe_library("pangocairo") {
                println!("cargo:rerun-if-changed=src/menu/popup.c");
                println!("cargo:rustc-cfg=wayland_popup");
                cc::Build::new()
                    .includes(cairo.include_paths)
                    .file("src/menu/popup.c")
                    .compile("wayland_menu");
            }
            let lib = pkg_config::Config::new()
                .cargo_metadata(false)
                .atleast_version("1.17")
                .probe("libheif")
                .unwrap();
            build.includes(lib.include_paths);
            for path in lib.link_paths {
                println!("cargo:rustc-link-search=native={}", path.display());
            }
            "src/loading/libheif.c"
        }
        _ => return,
    };
    println!("cargo:rerun-if-changed=src/loading/heic.h");
    println!("cargo:rerun-if-changed={source}");
    build.file(source).compile("heic");
    if std::env::var("CARGO_CFG_TARGET_OS").unwrap() == "linux" {
        println!("cargo:rustc-link-lib=heif");
    }
}
