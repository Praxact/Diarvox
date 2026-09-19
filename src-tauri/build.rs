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
    tauri_build::build()
}
