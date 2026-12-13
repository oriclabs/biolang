//! Environment variables. WebAssembly has none of its own and asks the program
//! around it.

#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn variable(name: &str) -> Option<String> {
    std::env::var(name).ok()
}

#[cfg(target_arch = "wasm32")]
pub(crate) use crate::around::variable;
