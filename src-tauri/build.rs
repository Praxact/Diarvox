use std::{fs, path::Path};

fn watch_directory(path: &Path) {
    println!("cargo:rerun-if-changed={}", path.display());

    let Ok(entries) = fs::read_dir(path) else {
        return;
    };

    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            watch_directory(&path);
        } else {
            println!("cargo:rerun-if-changed={}", path.display());
        }
    }
}

fn main() {
    // Tauri embeds frontendDist into the executable, but tauri-build only
    // watches tauri.conf.json / capabilities — NOT ../dist. Without the
    // explicit watch below, `npm run build` + `cargo build --release` reuses
    // the previous build's embedded assets and the exe ships a stale UI
    // (e.g. an old Save handler while the browser dev server works fine).
    // Cargo stats a watched directory's own mtime only, so recurse and watch
    // every file: content edits trigger via file mtimes, add/remove/rename
    // via the directory mtimes.
    // NOTE: path is relative to src-tauri/ (this manifest's directory).
watch_directory(Path::new("../dist"));

      // Embed the multi-size ICO as the exe icon resource. Without this, tauri-build
      // falls back to `icons/icon.png` (a single 256x256 bitmap), so Windows gets one
      // oversized image and downscales it for the taskbar/titlebar — visibly blurry.
      // icon.ico carries 16/24/32/48/64/128/256 and lets Windows pick an exact match.
      let mut windows = tauri_build::WindowsAttributes::new();
      windows = windows.window_icon_path("icons/icon.ico");
      let attributes = tauri_build::Attributes::new().windows_attributes(windows);
      tauri_build::try_build(attributes).expect("failed to run tauri-build")
}
