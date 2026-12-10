// Routine registration happens in Rust (extendr); forward R's call to it so
// the linker keeps the Rust library.
void R_init_biolang_extendr(void *dll);

void R_init_biolang(void *dll) {
    R_init_biolang_extendr(dll);
}
