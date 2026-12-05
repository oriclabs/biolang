//! `bl run --trace`: every `|>` stage reports what went in, what came out and
//! how long it took, without the script changing.

use bl_core::error::BioLangError;
use bl_core::value::Value;
use bl_lexer::Lexer;
use bl_parser::Parser;
use bl_runtime::pipe_trace::{PipeSize, PipeStage};
use bl_runtime::Interpreter;

fn traced(code: &str) -> (Result<Value, BioLangError>, Vec<PipeStage>) {
    let tokens = Lexer::new(code).tokenize().unwrap();
    let parsed = Parser::new(tokens).parse().unwrap();
    assert!(parsed.errors.is_empty(), "{code}: {:?}", parsed.errors);
    let mut interpreter = Interpreter::new();
    interpreter.pipe_trace = Some(Vec::new());
    let result = interpreter.run(&parsed.program);
    (result, interpreter.pipe_trace.take().unwrap())
}

fn source<'a>(code: &'a str, stage: &PipeStage) -> &'a str {
    &code[stage.span.start..stage.span.end]
}

#[test]
fn each_stage_records_what_went_in_and_what_came_out() {
    let code = "[1, 2, 3, 4, 5, 6] |> filter(|x| x > 2) |> map(|x| x * 2) |> len()";
    let (result, stages) = traced(code);
    assert_eq!(format!("{}", result.unwrap()), "4");
    let seen: Vec<(&str, PipeSize, PipeSize)> = stages
        .iter()
        .map(|s| (source(code, s), s.rows_in, s.rows_out))
        .collect();
    assert_eq!(
        seen,
        vec![
            ("filter(|x| x > 2)", PipeSize::Count(6), PipeSize::Count(4)),
            ("map(|x| x * 2)", PipeSize::Count(4), PipeSize::Count(4)),
            ("len()", PipeSize::Count(4), PipeSize::Other),
        ]
    );
    assert!(stages.iter().all(|s| s.calls == 1 && !s.failed));
}

#[test]
fn a_stage_that_runs_many_times_is_one_line_with_totals() {
    let code = "fn big(xs) { xs |> filter(|x| x > 1) }\nlet a = big([1, 2, 3])\nlet b = big([0, 5])\nlet c = big([9])\nlen(a) + len(b) + len(c)";
    let (result, stages) = traced(code);
    assert_eq!(format!("{}", result.unwrap()), "4");
    assert_eq!(stages.len(), 1);
    assert_eq!(stages[0].calls, 3);
    assert_eq!(stages[0].rows_in, PipeSize::Count(6));
    assert_eq!(stages[0].rows_out, PipeSize::Count(4));
}

#[test]
fn the_stage_that_fails_is_the_last_one_recorded() {
    let code = "[1, 2] |> map(|x| x - \"a\") |> len()";
    let (result, stages) = traced(code);
    assert!(result.is_err());
    assert_eq!(stages.len(), 1);
    assert_eq!(source(code, &stages[0]), "map(|x| x - \"a\")");
    assert!(stages[0].failed);
    assert_eq!(stages[0].rows_in, PipeSize::Count(2));
}

#[test]
fn a_table_is_counted_in_rows() {
    let code = "let t = table({a: [1, 2, 3], b: [4, 5, 6]})\nt |> filter(|r| r.a > 5)";
    let (result, stages) = traced(code);
    result.unwrap();
    assert_eq!(stages.len(), 1);
    assert_eq!(stages[0].rows_in, PipeSize::Count(3));
    assert_eq!(stages[0].rows_out, PipeSize::Count(0));
}

#[test]
fn nothing_is_collected_unless_asked() {
    let tokens = Lexer::new("[1, 2] |> len()").tokenize().unwrap();
    let parsed = Parser::new(tokens).parse().unwrap();
    let mut interpreter = Interpreter::new();
    interpreter.run(&parsed.program).unwrap();
    assert!(interpreter.pipe_trace.is_none());
}
