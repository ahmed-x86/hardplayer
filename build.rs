fn main() {
    println!("cargo:rerun-if-changed=ui/main.slint");
    println!("cargo:rustc-link-lib=mpv");
    slint_build::compile("ui/main.slint").expect("failed to compile the Slint UI");
}
