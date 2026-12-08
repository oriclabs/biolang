fn main() {
    // On macOS an extension module leaves Python's symbols for the
    // interpreter that loads it to supply; tell the linker so, as maturin
    // does, so `cargo build --workspace` links there too. Elsewhere this
    // does nothing.
    pyo3_build_config::add_extension_module_link_args();
}
