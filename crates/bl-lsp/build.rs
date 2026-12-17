//! On Windows with the MSVC linker, opengl32.dll is delay-loaded: wgpu links
//! it for its OpenGL backend, which BioLang does not use on Windows, and a
//! process that has loaded it takes about 60 ms longer to exit. Delay-loading
//! means it is loaded only if OpenGL is ever called.
fn main() {
    let windows = std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows");
    let msvc = std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc");
    if windows && msvc {
        println!("cargo:rustc-link-arg=/DELAYLOAD:opengl32.dll");
        println!("cargo:rustc-link-arg=delayimp.lib");
    }
}
