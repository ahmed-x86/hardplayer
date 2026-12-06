fn main() {
    // The UI is split into many small .slint files (one element per file);
    // watch every one of them so editing any sub-file rebuilds the UI.
    watch_slint_dir(std::path::Path::new("ui"));
    println!("cargo:rustc-link-lib=mpv");
    slint_build::compile("ui/main.slint").expect("failed to compile the Slint UI");
}

fn watch_slint_dir(dir: &std::path::Path) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            watch_slint_dir(&path);
        } else if path.extension().is_some_and(|ext| ext == "slint") {
            println!("cargo:rerun-if-changed={}", path.display());
        }
    }
}
