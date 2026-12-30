//! Gives the exe its icon. `assets/icon.res` is `icon.rc` compiled by Microsoft's `rc /fo icon.res icon.rc`.
fn main() {
    let dir = std::env::var("CARGO_MANIFEST_DIR").expect("cargo sets it");
    println!("cargo:rerun-if-changed=assets/icon.res");
    println!("cargo:rustc-link-arg-bins={dir}/assets/icon.res");
}
