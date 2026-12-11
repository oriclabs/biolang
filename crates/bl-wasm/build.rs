//! Link the WebAssembly module with a 4 MB stack instead of Rust's default
//! 1 MB. A BioLang call takes several kilobytes of stack, so 1 MB ran out
//! within a couple of hundred nested calls: the module trapped with "memory
//! access out of bounds" and could not be used again. The interpreter now
//! refuses a call with a RecursionLimit error once it has used 2 MB (see
//! WASM_STACK_BUDGET in bl-runtime's interpreter), and the rest is room for
//! the builtins it calls.

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    if std::env::var("CARGO_CFG_TARGET_ARCH").as_deref() == Ok("wasm32") {
        println!("cargo:rustc-link-arg-cdylib=-zstack-size=4194304");
    }
}
