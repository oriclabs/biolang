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
    let seen: Vec<(&str, PipeSize, Option<PipeSize>)> = stages
        .iter()
        .map(|s| (source(code, s), s.rows_in, s.rows_out))
        .collect();
    assert_eq!(
        seen,
        vec![
            (
                "filter(|x| x > 2)",
                PipeSize::Count(6),
                Some(PipeSize::Count(4))
            ),
            (
                "map(|x| x * 2)",
                PipeSize::Count(4),
                Some(PipeSize::Count(4))
            ),
            ("len()", PipeSize::Count(4), Some(PipeSize::Other)),
        ]
    );
    assert!(stages.iter().all(|s| s.calls == 1 && s.failures == 0));
}

#[test]
fn a_stage_that_runs_many_times_is_one_line_with_totals() {
    let code = "fn big(xs) { xs |> filter(|x| x > 1) }\nlet a = big([1, 2, 3])\nlet b = big([0, 5])\nlet c = big([9])\nlen(a) + len(b) + len(c)";
    let (result, stages) = traced(code);
    assert_eq!(format!("{}", result.unwrap()), "4");
    assert_eq!(stages.len(), 1);
    assert_eq!(stages[0].calls, 3);
    assert_eq!(stages[0].rows_in, PipeSize::Count(6));
    assert_eq!(stages[0].rows_out, Some(PipeSize::Count(4)));
}

#[test]
fn the_stage_that_fails_is_the_last_one_recorded() {
    let code = "[1, 2] |> map(|x| x - \"a\") |> len()";
    let (result, stages) = traced(code);
    assert!(result.is_err());
    assert_eq!(stages.len(), 1);
    assert_eq!(source(code, &stages[0]), "map(|x| x - \"a\")");
    assert_eq!(stages[0].failures, 1);
    assert_eq!(stages[0].rows_out, None);
    assert_eq!(stages[0].rows_in, PipeSize::Count(2));
}

#[test]
fn a_table_is_counted_in_rows() {
    let code = "let t = table({a: [1, 2, 3], b: [4, 5, 6]})\nt |> filter(|r| r.a > 5)";
    let (result, stages) = traced(code);
    result.unwrap();
    assert_eq!(stages.len(), 1);
    assert_eq!(stages[0].rows_in, PipeSize::Count(3));
    assert_eq!(stages[0].rows_out, Some(PipeSize::Count(0)));
}

#[test]
fn nothing_is_collected_unless_asked() {
    let tokens = Lexer::new("[1, 2] |> len()").tokenize().unwrap();
    let parsed = Parser::new(tokens).parse().unwrap();
    let mut interpreter = Interpreter::new();
    interpreter.run(&parsed.program).unwrap();
    assert!(interpreter.pipe_trace.is_none());
}

#[test]
fn a_stage_inside_an_imported_function_belongs_to_the_file_it_is_written_in() {
    let dir = tempfile::tempdir().unwrap();
    // Padding puts the module's stage at byte offsets the main file does not have.
    let module = format!(
        "# {}\nfn keep(xs) {{ xs |> filter(|x| x > 1) }}\n",
        "padding ".repeat(40)
    );
    let module_path = dir.path().join("helpers.bl");
    std::fs::write(&module_path, &module).unwrap();
    let main = "import \"helpers.bl\" as h\nlet a = h.keep([1, 2, 3]) |> len()\na";
    let main_path = dir.path().join("main.bl");
    std::fs::write(&main_path, main).unwrap();

    let tokens = Lexer::new(main).tokenize().unwrap();
    let parsed = Parser::new(tokens).parse().unwrap();
    let mut interpreter = Interpreter::new();
    interpreter.set_current_file(Some(main_path.clone()));
    interpreter.pipe_trace = Some(Vec::new());
    assert_eq!(
        format!("{}", interpreter.run(&parsed.program).unwrap()),
        "2"
    );
    let stages = interpreter.pipe_trace.take().unwrap();
    assert_eq!(stages.len(), 2, "{stages:?}");

    let in_module = stages
        .iter()
        .find(|s| s.rows_in == PipeSize::Count(3))
        .unwrap();
    let file = in_module.file.as_ref().expect("the stage knows its file");
    assert_eq!(file.file_name().unwrap(), "helpers.bl", "{file:?}");
    assert_eq!(
        &module[in_module.span.start..in_module.span.end],
        "filter(|x| x > 1)"
    );

    let in_main = stages
        .iter()
        .find(|s| s.rows_in == PipeSize::Count(2))
        .unwrap();
    assert_eq!(
        in_main.file.as_ref().unwrap().file_name().unwrap(),
        "main.bl"
    );
    assert_eq!(&main[in_main.span.start..in_main.span.end], "len()");
}

#[test]
fn a_stage_that_failed_once_still_counts_the_runs_that_worked() {
    let code = "fn less(xs, by) { xs |> map(|x| x - by) }\n\
                let first = try { less([1, 2], \"a\") } catch e { [] }\n\
                let second = less([1, 2, 3], 1)\nlet third = try { less([4], \"b\") } catch e { [] }\nlen(second)";
    let (result, stages) = traced(code);
    assert_eq!(format!("{}", result.unwrap()), "3");
    assert_eq!(stages.len(), 1);
    assert_eq!(stages[0].calls, 3);
    assert_eq!(stages[0].failures, 2);
    assert_eq!(stages[0].rows_in, PipeSize::Count(6));
    assert_eq!(stages[0].rows_out, Some(PipeSize::Count(3)));
}

#[test]
fn stages_are_listed_in_the_order_they_start() {
    let code = "[[1, 2], [3]] |> map(|xs| xs |> len()) |> sum()";
    let (result, stages) = traced(code);
    assert_eq!(format!("{}", result.unwrap()), "3");
    let order: Vec<&str> = stages.iter().map(|s| source(code, s)).collect();
    assert_eq!(order, vec!["map(|xs| xs |> len())", "len()", "sum()"]);
}

fn traced_with_module(
    module: &str,
    main: &str,
    main_file: bool,
) -> (std::path::PathBuf, Vec<PipeStage>) {
    let dir = tempfile::tempdir().unwrap().keep();
    let module_path = dir.join("helpers.bl");
    std::fs::write(&module_path, module).unwrap();
    let main = main.replace("HELPERS", &module_path.to_string_lossy().replace('\\', "/"));
    let tokens = Lexer::new(&main).tokenize().unwrap();
    let parsed = Parser::new(tokens).parse().unwrap();
    assert!(parsed.errors.is_empty(), "{:?}", parsed.errors);
    let mut interpreter = Interpreter::new();
    if main_file {
        interpreter.set_current_file(Some(dir.join("main.bl")));
    }
    interpreter.pipe_trace = Some(Vec::new());
    interpreter.run(&parsed.program).unwrap();
    (dir, interpreter.pipe_trace.take().unwrap())
}

fn file_name(stage: &PipeStage) -> Option<String> {
    stage
        .file
        .as_ref()
        .map(|f| f.file_name().unwrap().to_string_lossy().into_owned())
}

#[test]
fn a_lambda_from_code_with_no_file_is_not_charged_to_the_module_it_was_passed_to() {
    let module = "fn each(xs, f) { xs |> map(f) }\n";
    let main = "import \"HELPERS\" as h\nh.each([[1, 2], [3]], |xs| xs |> len())";
    let (_, stages) = traced_with_module(module, main, false);
    assert_eq!(stages.len(), 2, "{stages:?}");
    let in_module = stages
        .iter()
        .find(|s| s.rows_in == PipeSize::Count(2) && s.calls == 1)
        .unwrap();
    assert_eq!(file_name(in_module).as_deref(), Some("helpers.bl"));
    let in_lambda = stages.iter().find(|s| s.calls == 2).unwrap();
    assert_eq!(file_name(in_lambda), None, "{stages:?}");
}

#[test]
fn an_overloaded_operator_is_charged_to_the_file_that_defines_it() {
    let module = "fn plus(a, b) { a + b }\n";
    let main = "import \"HELPERS\" as h\nstruct Pair { x, y }\nimpl Pair {\n    fn add(self, other) { [self.x, other.x] |> sum() }\n}\n\
                h.plus(Pair { x: 1, y: 0 }, Pair { x: 2, y: 0 })";
    let (_, stages) = traced_with_module(module, main, true);
    assert_eq!(stages.len(), 1, "{stages:?}");
    assert_eq!(file_name(&stages[0]).as_deref(), Some("main.bl"));
}
