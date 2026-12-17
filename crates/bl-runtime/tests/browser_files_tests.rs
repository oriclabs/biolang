//! Files handed to the runtime by its host (a browser page, a notebook) for
//! readers that need bytes: .sav, .dta, .xlsx, .pzfx. Native builds read the
//! disk; the browser build reads from here.

use bl_runtime::browser_files::{
    clear_files, read_registered, register_file, set_bytes_hook, unregister_file,
};
use std::sync::Arc;

#[test]
fn a_registered_file_is_read_by_any_spelling_of_its_path() {
    clear_files();
    register_file("data/survey.sav", vec![1, 2, 3]);
    assert_eq!(
        read_registered("data/survey.sav", "read_sav").unwrap(),
        vec![1, 2, 3]
    );
    assert_eq!(
        read_registered("./data/survey.sav", "read_sav").unwrap(),
        vec![1, 2, 3]
    );
    assert_eq!(
        read_registered("data\\survey.sav", "read_sav").unwrap(),
        vec![1, 2, 3]
    );
    unregister_file("data/survey.sav");
    assert!(read_registered("data/survey.sav", "read_sav").is_err());
}

#[test]
fn the_host_is_asked_when_a_file_was_not_registered() {
    clear_files();
    set_bytes_hook(Some(Arc::new(|path: &str| {
        if path == "trial.dta" {
            Ok(vec![9, 9])
        } else {
            Err(format!("no file '{path}' in this workspace"))
        }
    })));
    assert_eq!(
        read_registered("trial.dta", "read_dta").unwrap(),
        vec![9, 9]
    );
    let error = read_registered("other.dta", "read_dta")
        .unwrap_err()
        .into_info()
        .message;
    set_bytes_hook(None);
    assert!(
        error.contains("read_dta()") && error.contains("no file 'other.dta'"),
        "{error}"
    );
}

#[test]
fn an_unknown_file_says_how_to_provide_it() {
    clear_files();
    set_bytes_hook(None);
    let error = read_registered("cohort.xlsx", "read_excel")
        .unwrap_err()
        .into_info()
        .message;
    assert!(error.contains("read_excel(): 'cohort.xlsx'"), "{error}");
    assert!(error.contains("register_file"), "{error}");
}
