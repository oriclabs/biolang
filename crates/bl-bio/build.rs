//! Tells bl-runtime's build script where this crate's source is: it reads
//! the option keys the readers and writers take (bl-runtime/build.rs). In
//! the workspace it would find the folder beside its own; from crates.io
//! the two crates are unpacked apart, and this is how it finds it.

fn main() {
    let manifest = std::env::var("CARGO_MANIFEST_DIR").unwrap();
    let src = std::path::Path::new(&manifest).join("src");
    println!("cargo:src={}", src.display());
    println!("cargo:rerun-if-changed=build.rs");
}
