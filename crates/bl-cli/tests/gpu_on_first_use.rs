//! A run that never reaches a GPU operation must not start a GPU.
//!
//! Looking for one (wgpu adapter discovery) took about half a second, and the
//! run header did it before every script, so `bl run` of a one-line script
//! took 0.6 s where it takes 0.13 s without the probe.

use std::process::Command;

#[test]
fn the_run_header_does_not_start_a_gpu() {
    let directory = tempfile::tempdir().unwrap();
    let script = directory.path().join("hello.bl");
    std::fs::write(&script, "println(1 + 1)\n").unwrap();
    let record = directory.path().join("record.json");
    let output = Command::new(env!("CARGO_BIN_EXE_bl"))
        .env("BIOLANG_GPU", "auto")
        .arg("run")
        .arg(&script)
        .arg("--record")
        .arg(&record)
        .output()
        .expect("run bl");
    assert!(output.status.success(), "{output:?}");
    let stderr = String::from_utf8_lossy(&output.stderr);
    let header = stderr
        .lines()
        .find(|line| line.contains("compute backend:"))
        .expect("compute backend line");
    // A started GPU is described as "GPU: <adapter> via <API>".
    assert!(
        !header.contains("GPU: "),
        "the header started a GPU: {header}"
    );

    let manifest: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&record).unwrap()).unwrap();
    let backend = manifest["compute"]["backend"].as_str().unwrap();
    assert!(backend.contains("CPU f64"), "{backend}");
    assert!(
        !backend.contains("GPU: "),
        "the record started a GPU: {backend}"
    );
}
