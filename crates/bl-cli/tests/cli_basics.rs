//! What the everyday commands do with the inputs people actually give them
//! by mistake: a folder, a project that already exists, a notebook with a
//! broken cell.

use std::fs;
use std::path::Path;
use std::process::{Command, Output};

fn bl(dir: &Path) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_bl"));
    // A throwaway home keeps history, caches and the update check out of the
    // developer's own.
    command
        .current_dir(dir)
        .env("USERPROFILE", dir)
        .env("HOME", dir)
        .arg("--no-gpu");
    command
}

fn text(output: &Output) -> String {
    format!(
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    )
}

#[test]
fn init_leaves_an_existing_manifest_alone() {
    let directory = tempfile::tempdir().unwrap();
    let manifest = directory.path().join("biolang.toml");
    let mine = "[package]\nname = \"mine\"\nversion = \"9.9.9\"\n";
    fs::write(&manifest, mine).unwrap();

    let output = bl(directory.path()).arg("init").output().unwrap();

    assert_eq!(fs::read_to_string(&manifest).unwrap(), mine);
    assert_eq!(output.status.code(), Some(1), "{}", text(&output));
    assert!(text(&output).contains("already"), "{}", text(&output));
}

#[test]
fn init_creates_a_project_in_an_empty_folder() {
    let directory = tempfile::tempdir().unwrap();

    let output = bl(directory.path()).arg("init").output().unwrap();

    assert!(output.status.success(), "{}", text(&output));
    assert!(directory.path().join("biolang.toml").exists());
    assert!(directory.path().join("main.bl").exists());
}

#[test]
fn a_notebook_with_a_failing_cell_exits_nonzero_after_running_the_rest() {
    let directory = tempfile::tempdir().unwrap();
    let notebook = directory.path().join("analysis.bl.md");
    fs::write(
        &notebook,
        "# Title\n\n```biolang\nlet z = no_such_name\n```\n\n```biolang\nprintln(\"later cell\")\n```\n",
    )
    .unwrap();

    let output = bl(directory.path())
        .args(["notebook", "analysis.bl.md"])
        .output()
        .unwrap();

    let shown = text(&output);
    assert!(shown.contains("later cell"), "{shown}");
    assert!(shown.contains("1 of 2 cells failed"), "{shown}");
    assert_eq!(output.status.code(), Some(1), "{shown}");
}

#[test]
fn a_notebook_whose_cells_all_run_exits_zero() {
    let directory = tempfile::tempdir().unwrap();
    fs::write(
        directory.path().join("ok.bl.md"),
        "```biolang\nprintln(1 + 1)\n```\n",
    )
    .unwrap();

    let output = bl(directory.path())
        .args(["notebook", "ok.bl.md"])
        .output()
        .unwrap();

    assert!(output.status.success(), "{}", text(&output));
    assert!(!text(&output).contains("failed"), "{}", text(&output));
}

#[test]
fn running_a_folder_says_it_is_a_folder() {
    let directory = tempfile::tempdir().unwrap();
    fs::create_dir(directory.path().join("scripts")).unwrap();
    fs::write(directory.path().join("s.bl"), "println(1)\n").unwrap();

    let output = bl(directory.path())
        .args(["run", "scripts"])
        .output()
        .unwrap();

    let shown = text(&output);
    assert_eq!(output.status.code(), Some(1), "{shown}");
    assert!(shown.contains("'scripts' is a folder"), "{shown}");
    assert!(!shown.contains("did you mean"), "{shown}");
}

#[test]
fn a_notebook_whose_chat_cell_fails_exits_nonzero() {
    let directory = tempfile::tempdir().unwrap();
    fs::write(
        directory.path().join("chat.bl.md"),
        "```biolang
# @chat
Summarise this run.
```
",
    )
    .unwrap();

    // No provider configured, so the chat call cannot succeed.
    let output = bl(directory.path())
        .args(["notebook", "chat.bl.md"])
        .env_remove("ANTHROPIC_API_KEY")
        .env_remove("OPENAI_API_KEY")
        .env_remove("OLLAMA_MODEL")
        .env_remove("LLM_BASE_URL")
        .output()
        .unwrap();

    assert_eq!(output.status.code(), Some(1), "{}", text(&output));
}

#[test]
fn doctor_lists_the_programs_the_transfer_functions_need() {
    let directory = tempfile::tempdir().unwrap();

    let output = bl(directory.path()).arg("doctor").output().unwrap();

    let shown = text(&output);
    assert!(shown.contains("File transfer and cloud storage"), "{shown}");
    for program in ["aws", "gsutil", "rsync", "ascp", "prefetch"] {
        assert!(shown.contains(program), "{program} missing from:\n{shown}");
    }
    assert!(shown.contains("s3_download"), "{shown}");
}

#[test]
fn run_warns_before_starting_when_a_needed_program_is_missing() {
    let directory = tempfile::tempdir().unwrap();
    fs::write(
        directory.path().join("sync.bl"),
        "println(\"started\")\nif false {\n    s3_download(\"s3://bucket/key\")\n}\n",
    )
    .unwrap();

    // An empty PATH: no helper program can be found.
    let output = bl(directory.path())
        .args(["run", "sync.bl"])
        .env("PATH", directory.path())
        .output()
        .unwrap();

    let shown = text(&output);
    assert!(output.status.success(), "{shown}");
    assert!(shown.contains("s3_download()"), "{shown}");
    assert!(shown.contains("the AWS CLI"), "{shown}");
    assert!(shown.contains("started"), "{shown}");
}

#[test]
fn run_warns_when_a_new_list_is_thrown_away() {
    // `push` returns a new list. On a line of its own the list is dropped and
    // `xs` stays [1]; the run goes on, but now it says why.
    let directory = tempfile::tempdir().unwrap();
    fs::write(
        directory.path().join("lists.bl"),
        "let xs = [1]\npush(xs, 2)\nprintln(xs)\n",
    )
    .unwrap();

    let output = bl(directory.path())
        .args(["run", "lists.bl"])
        .output()
        .unwrap();

    let shown = text(&output);
    assert!(output.status.success(), "{shown}");
    assert!(shown.contains("warning: line 2:"), "{shown}");
    assert!(shown.contains("xs = push(xs, ...)"), "{shown}");
    assert!(
        String::from_utf8_lossy(&output.stdout).contains("[1]"),
        "{shown}"
    );
}

#[test]
fn check_reports_a_thrown_away_result_without_failing() {
    let directory = tempfile::tempdir().unwrap();
    fs::write(
        directory.path().join("lists.bl"),
        "let acc = []\nfor x in [1, 2] {\n  push(acc, x)\n}\nprintln(acc)\n",
    )
    .unwrap();

    let output = bl(directory.path())
        .args(["check", "lists.bl"])
        .output()
        .unwrap();

    let shown = text(&output);
    assert!(output.status.success(), "{shown}");
    assert!(shown.contains("lists.bl: warning: line 3:"), "{shown}");
    assert!(shown.contains("Checked 1 BioLang file"), "{shown}");
}

#[test]
fn trace_shows_where_a_pipeline_ran_out_of_rows() {
    let directory = tempfile::tempdir().unwrap();
    let script = "let kept = [1, 2, 3, 4]\n  |> filter(|x| x > 1)\n  |> filter(|x| x > 10)\n  |> map(|x| x * 2)\nprintln(len(kept))\n";
    fs::write(directory.path().join("p.bl"), script).unwrap();

    let plain = bl(directory.path()).args(["run", "p.bl"]).output().unwrap();
    assert!(!text(&plain).contains("Pipe trace"), "{}", text(&plain));

    let output = bl(directory.path())
        .args(["run", "--trace", "p.bl"])
        .output()
        .unwrap();
    let report = String::from_utf8_lossy(&output.stderr).into_owned();
    assert_eq!(output.status.code(), Some(0), "{report}");
    assert_eq!(String::from_utf8_lossy(&output.stdout).trim(), "0");
    let line = |needle: &str| -> Vec<String> {
        let found = report
            .lines()
            .find(|l| l.contains(needle))
            .unwrap_or_else(|| panic!("no {needle} in:\n{report}"));
        found.split_whitespace().map(str::to_string).collect()
    };
    // line, stage words..., in, out, time, unit
    let first = line("x > 1)");
    assert_eq!(
        (first[0].as_str(), first[5].as_str(), first[6].as_str()),
        ("2", "4", "3"),
        "{report}"
    );
    let second = report.lines().find(|l| l.contains("x > 10)")).unwrap();
    assert!(second.contains("nothing left after this stage"), "{report}");
    assert_eq!(report.matches("nothing left").count(), 1, "{report}");
}

#[test]
fn trace_still_reports_when_the_script_fails() {
    let directory = tempfile::tempdir().unwrap();
    fs::write(
        directory.path().join("p.bl"),
        "[1, 2] |> map(|x| x * 2) |> map(|x| x - \"a\") |> len()\n",
    )
    .unwrap();
    let output = bl(directory.path())
        .args(["run", "--trace", "p.bl"])
        .output()
        .unwrap();
    let report = String::from_utf8_lossy(&output.stderr).into_owned();
    assert_ne!(output.status.code(), Some(0));
    let failed = report
        .lines()
        .find(|l| l.contains("x - \"a\")"))
        .unwrap_or_else(|| panic!("{report}"));
    assert!(failed.contains("failed"), "{report}");
    assert!(
        !report.contains("len()  "),
        "a stage after the failure never ran:\n{report}"
    );
}

#[test]
fn mismatched_interval_tables_are_warned_about_once() {
    let directory = tempfile::tempdir().unwrap();
    fs::write(
        directory.path().join("peaks.bed"),
        "chr1\t99\t200\nchr2\t10\t20\n",
    )
    .unwrap();
    fs::write(
        directory.path().join("genes.gff"),
        "##gff-version 3\n1\tsrc\tgene\t100\t500\t.\t+\t.\tID=g1\n",
    )
    .unwrap();
    let script = "let peaks = read_bed(\"peaks.bed\")\nlet genes = read_gff(\"genes.gff\")\n\
                  println(nrow(intersect(peaks, genes)))\nprintln(nrow(intersect(peaks, genes)))\n\
                  println(nrow(intersect(peaks, peaks)))\n";
    fs::write(directory.path().join("p.bl"), script).unwrap();
    let output = bl(directory.path()).args(["run", "p.bl"]).output().unwrap();
    let errors = String::from_utf8_lossy(&output.stderr).into_owned();
    assert_eq!(output.status.code(), Some(0), "{errors}");
    assert_eq!(
        String::from_utf8_lossy(&output.stdout)
            .split_whitespace()
            .collect::<Vec<_>>(),
        ["0", "0", "2"]
    );
    assert_eq!(
        errors.matches("name no sequence the same way").count(),
        1,
        "{errors}"
    );
    assert!(
        errors.contains("the first has chr1, chr2, the second has 1."),
        "{errors}"
    );
    assert_eq!(
        errors
            .matches("BED columns and the second has GFF columns")
            .count(),
        1,
        "{errors}"
    );
    // Captured, not a terminal: no colour codes.
    assert!(
        errors
            .lines()
            .filter(|l| l.contains("Warning"))
            .all(|l| !l.contains('\u{1b}')),
        "{errors:?}"
    );

    // With --events a warning is an event, and stderr stays clean.
    let output = bl(directory.path())
        .args(["run", "--events", "p.bl"])
        .output()
        .unwrap();
    let events = String::from_utf8_lossy(&output.stdout).into_owned();
    let warnings: Vec<serde_json::Value> = events
        .lines()
        .filter_map(|line| serde_json::from_str::<serde_json::Value>(line).ok())
        .filter(|event| event["event"] == "warning")
        .collect();
    assert_eq!(warnings.len(), 2, "{events}");
    assert!(
        warnings[0]["message"]
            .as_str()
            .unwrap()
            .contains("name no sequence the same way"),
        "{events}"
    );
    assert!(
        !String::from_utf8_lossy(&output.stderr).contains("Warning"),
        "{:?}",
        output.stderr
    );
}

#[test]
fn a_trace_puts_a_stage_in_an_imported_function_against_its_own_file() {
    let directory = tempfile::tempdir().unwrap();
    fs::write(
        directory.path().join("helpers.bl"),
        "fn keep(xs) { xs |> filter(|x| x > 1) }\n",
    )
    .unwrap();
    fs::write(
        directory.path().join("p.bl"),
        "import \"helpers.bl\" as h\nprintln(h.keep([1, 2, 3]) |> len())\n",
    )
    .unwrap();
    let output = bl(directory.path())
        .args(["run", "--trace", "p.bl"])
        .output()
        .unwrap();
    let errors = String::from_utf8_lossy(&output.stderr).into_owned();
    assert_eq!(output.status.code(), Some(0), "{errors}");
    let line = errors
        .lines()
        .find(|l| l.contains("filter("))
        .unwrap_or_else(|| panic!("{errors}"));
    assert!(line.contains("helpers.bl:1"), "{errors}");
}

#[test]
fn the_fix_a_chromosome_warning_suggests_works() {
    let directory = tempfile::tempdir().unwrap();
    fs::write(directory.path().join("a.bed"), "chr1\t99\t200\n").unwrap();
    fs::write(directory.path().join("b.bed"), "1\t99\t200\n").unwrap();
    let script = "let a = read_bed(\"a.bed\")\nlet b = read_bed(\"b.bed\")\n\
                  println(nrow(bed_intersect(strip_chr(a), b)))\nprintln(nrow(intersect(a, add_chr(b))))\n";
    fs::write(directory.path().join("p.bl"), script).unwrap();
    let output = bl(directory.path()).args(["run", "p.bl"]).output().unwrap();
    let errors = String::from_utf8_lossy(&output.stderr).into_owned();
    assert_eq!(output.status.code(), Some(0), "{errors}");
    assert_eq!(
        String::from_utf8_lossy(&output.stdout)
            .split_whitespace()
            .collect::<Vec<_>>(),
        ["1", "1"]
    );
    assert!(!errors.contains("Warning"), "{errors}");
}

#[test]
fn bed_intersect_warns_about_a_chr_prefix_on_one_side() {
    let directory = tempfile::tempdir().unwrap();
    fs::write(directory.path().join("a.bed"), "chr1\t99\t200\n").unwrap();
    fs::write(directory.path().join("b.bed"), "1\t99\t200\n").unwrap();
    let script = "let a = read_bed(\"a.bed\")\nlet b = read_bed(\"b.bed\")\n\
                  println(nrow(bed_intersect(a, b)))\nprintln(nrow(bed_intersect(a, a)))\n";
    fs::write(directory.path().join("p.bl"), script).unwrap();
    let output = bl(directory.path()).args(["run", "p.bl"]).output().unwrap();
    let errors = String::from_utf8_lossy(&output.stderr).into_owned();
    assert_eq!(output.status.code(), Some(0), "{errors}");
    assert_eq!(
        String::from_utf8_lossy(&output.stdout)
            .split_whitespace()
            .collect::<Vec<_>>(),
        ["0", "1"]
    );
    assert_eq!(
        errors
            .matches("bed_intersect(): the two inputs name no sequence the same way")
            .count(),
        1,
        "{errors}"
    );
    assert!(errors.contains("strip_chr()"), "{errors}");
}

#[test]
fn a_table_that_is_not_intervals_is_refused_without_a_warning_first() {
    let directory = tempfile::tempdir().unwrap();
    let script = "let a = table({chrom: [\"chr1\"], start: [1], end: [5]})\n\
                  let b = table({chrom: [\"1\"], begin: [1]})\nbed_intersect(a, b)\n";
    fs::write(directory.path().join("p.bl"), script).unwrap();
    let output = bl(directory.path()).args(["run", "p.bl"]).output().unwrap();
    let errors = String::from_utf8_lossy(&output.stderr).into_owned();
    assert_ne!(output.status.code(), Some(0), "{errors}");
    assert!(!errors.contains("Warning"), "{errors}");
}

#[test]
fn check_fails_on_a_misspelled_name_before_anything_runs() {
    let directory = tempfile::tempdir().unwrap();
    fs::write(
        directory.path().join("typo.bl"),
        "let reads = [1, 2]\nwrite_text(\"ran.txt\", \"yes\")\nprintln(lenn(reads))\n",
    )
    .unwrap();

    let output = bl(directory.path())
        .args(["check", "typo.bl"])
        .output()
        .unwrap();

    let shown = text(&output);
    assert_eq!(output.status.code(), Some(1), "{shown}");
    assert!(
        shown.contains("'lenn' is not defined; did you mean 'len'?"),
        "{shown}"
    );
    assert!(shown.contains("at line 3, column 9"), "{shown}");
    assert!(
        !directory.path().join("ran.txt").exists(),
        "check ran the script"
    );
}

#[test]
fn check_knows_the_names_a_module_beside_the_script_exports() {
    let directory = tempfile::tempdir().unwrap();
    fs::write(
        directory.path().join("helpers.bl"),
        "fn tidy(x) { x }\nlet LIMIT = 3\n",
    )
    .unwrap();
    fs::write(
        directory.path().join("main.bl"),
        "import \"helpers\"\nprintln(tidy(LIMIT))\nprintln(tidyy(1))\n",
    )
    .unwrap();

    let output = bl(directory.path())
        .args(["check", "main.bl"])
        .output()
        .unwrap();

    let shown = text(&output);
    assert_eq!(output.status.code(), Some(1), "{shown}");
    assert!(
        shown.contains("'tidyy' is not defined; did you mean 'tidy'?"),
        "{shown}"
    );
    assert!(!shown.contains("'LIMIT'"), "{shown}");
}

#[test]
fn run_warns_about_a_misspelled_name_before_it_starts() {
    let directory = tempfile::tempdir().unwrap();
    fs::write(
        directory.path().join("late.bl"),
        "println(\"step one\")\nprintln(cuont)\n",
    )
    .unwrap();

    let output = bl(directory.path())
        .args(["run", "late.bl"])
        .output()
        .unwrap();

    let errors = String::from_utf8_lossy(&output.stderr);
    let warning = errors
        .find("warning: line 2: 'cuont' is not defined")
        .unwrap_or_else(|| panic!("no warning: {}", text(&output)));
    let failure = errors
        .find("NameError")
        .unwrap_or_else(|| panic!("the run did not fail: {}", text(&output)));
    assert!(warning < failure, "{}", text(&output));
    // A warning, not a refusal: the script still ran up to the mistake.
    assert!(String::from_utf8_lossy(&output.stdout).contains("step one"));
}

fn has_escape(output: &Output) -> bool {
    text(output).contains('\u{1b}')
}

#[test]
fn piped_output_carries_no_colour_codes() {
    let directory = tempfile::tempdir().unwrap();
    fs::write(
        directory.path().join("ok.bl"),
        "let x = [1, 2]\nprintln(len(x))\n",
    )
    .unwrap();
    fs::write(
        directory.path().join("ok_test.bl"),
        "fn test_one() { assert 1 == 1 }\nfn test_two() { assert 1 == 2 }\n",
    )
    .unwrap();

    let run = bl(directory.path())
        .env_remove("FORCE_COLOR")
        .args(["run", "ok.bl"])
        .output()
        .unwrap();
    assert!(!has_escape(&run), "{:?}", text(&run));
    let test = bl(directory.path())
        .env_remove("FORCE_COLOR")
        .args(["test", "ok_test.bl"])
        .output()
        .unwrap();
    assert!(!has_escape(&test), "{:?}", text(&test));
    assert!(text(&test).contains("FAIL"), "{}", text(&test));
}

#[test]
fn colour_can_be_forced_and_refused() {
    let directory = tempfile::tempdir().unwrap();
    fs::write(directory.path().join("ok.bl"), "println(1)\n").unwrap();

    let always = bl(directory.path())
        .args(["--color", "always", "run", "ok.bl"])
        .output()
        .unwrap();
    assert!(has_escape(&always), "{:?}", text(&always));
    let forced = bl(directory.path())
        .env("FORCE_COLOR", "1")
        .args(["run", "ok.bl"])
        .output()
        .unwrap();
    assert!(has_escape(&forced), "{:?}", text(&forced));
    let never = bl(directory.path())
        .env("FORCE_COLOR", "1")
        .args(["--color", "never", "run", "ok.bl"])
        .output()
        .unwrap();
    assert!(!has_escape(&never), "{:?}", text(&never));
    // What the script itself prints is data: never coloured.
    assert!(
        String::from_utf8_lossy(&always.stdout).trim() == "1",
        "{:?}",
        text(&always)
    );
}

/// The REPL, fed `input` on stdin, with `args` before `repl`.
fn repl(dir: &Path, args: &[&str], envs: &[(&str, &str)], input: &str) -> Output {
    use std::io::Write;
    let mut command = bl(dir);
    command
        .env_remove("FORCE_COLOR")
        .env_remove("NO_COLOR")
        .args(args)
        .arg("repl")
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped());
    for (name, value) in envs {
        command.env(name, value);
    }
    let mut child = command.spawn().unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(input.as_bytes())
        .unwrap();
    child.wait_with_output().unwrap()
}

#[test]
fn the_repl_follows_the_colour_option() {
    let directory = tempfile::tempdir().unwrap();
    // A DNA value is drawn base by base in colour, and an error in red.
    let input = "let x = dna\"ACGT\"\nx\nno_such_name\n:quit\n";

    // `auto` on a pipe: plain.
    let piped = repl(directory.path(), &[], &[], input);
    assert!(!has_escape(&piped), "{:?}", text(&piped));
    assert!(text(&piped).contains("ACGT"), "{}", text(&piped));

    let always = repl(directory.path(), &["--color", "always"], &[], input);
    assert!(has_escape(&always), "{:?}", text(&always));

    // `never` wins even over FORCE_COLOR.
    let never = repl(
        directory.path(),
        &["--color", "never"],
        &[("FORCE_COLOR", "1")],
        input,
    );
    assert!(!has_escape(&never), "{:?}", text(&never));
}

#[test]
fn a_printed_table_is_styled_only_when_colour_is_on() {
    let directory = tempfile::tempdir().unwrap();
    fs::write(
        directory.path().join("t.bl"),
        "println(table({gene: [\"TP53\", \"BRCA1\"], score: [1.5, nil]}))\nprintln(\"plain\")\n",
    )
    .unwrap();
    let piped = bl(directory.path())
        .env_remove("FORCE_COLOR")
        .args(["run", "t.bl"])
        .output()
        .unwrap();
    let plain = String::from_utf8_lossy(&piped.stdout).to_string();
    assert!(!plain.contains('\u{1b}'), "{plain:?}");
    let always = bl(directory.path())
        .args(["--color", "always", "run", "t.bl"])
        .output()
        .unwrap();
    let styled = String::from_utf8_lossy(&always.stdout).to_string();
    assert!(styled.contains("\u{1b}[1m gene"), "{styled:?}");
    // A string the script prints is its own data and stays plain.
    assert!(
        styled.ends_with("\nplain\n") || styled.ends_with("\r\nplain\r\n"),
        "{styled:?}"
    );
}

#[test]
fn an_error_inside_an_f_string_points_at_its_own_line() {
    let directory = tempfile::tempdir().unwrap();
    fs::write(
        directory.path().join("f.bl"),
        "let a = 1\nlet s = \"x\"\nprintln(f\"value: {s.message}\")\n",
    )
    .unwrap();
    let output = bl(directory.path()).args(["run", "f.bl"]).output().unwrap();
    let all = text(&output);
    assert!(all.contains("at line 3, column 19"), "{all}");
    assert!(all.contains("| println(f\"value: {s.message}\")"), "{all}");
}

#[test]
fn fmt_refuses_a_file_that_does_not_parse_and_leaves_it_alone() {
    let directory = tempfile::tempdir().unwrap();
    let broken = "let x = (\nfn f( {\n";
    fs::write(directory.path().join("bad.bl"), broken).unwrap();
    for args in [
        vec!["fmt", "--stdout", "bad.bl"],
        vec!["fmt", "--check", "bad.bl"],
        vec!["fmt", "bad.bl"],
    ] {
        let output = bl(directory.path()).args(&args).output().unwrap();
        let shown = text(&output);
        assert!(!output.status.success(), "{args:?}: {shown}");
        assert!(shown.contains("bad.bl"), "{args:?}: {shown}");
        assert!(
            !String::from_utf8_lossy(&output.stdout).contains("fn f("),
            "{args:?}: {shown}"
        );
    }
    assert_eq!(
        fs::read_to_string(directory.path().join("bad.bl")).unwrap(),
        broken
    );

    fs::write(
        directory.path().join("good.bl"),
        "let x = 1\nif x > 0 {\nprintln(x)\n}\n",
    )
    .unwrap();
    let output = bl(directory.path())
        .args(["fmt", "--stdout", "good.bl"])
        .output()
        .unwrap();
    assert!(output.status.success(), "{}", text(&output));
    assert!(String::from_utf8_lossy(&output.stdout).contains("    println(x)"));
}

#[test]
fn a_missing_argument_is_shown_where_the_call_is() {
    let directory = tempfile::tempdir().unwrap();
    fs::write(
        directory.path().join("mylib.bl"),
        "# A comment the error used to point at.\nfn two(a, b) { a + b }\n\nfn outer() {\n    two(1)\n}\n",
    )
    .unwrap();
    // A call from the script: the script's line, not the module's.
    fs::write(
        directory.path().join("main.bl"),
        "import \"mylib.bl\" as m\n\nlet y = 2\nlet r = m.two(1)\n",
    )
    .unwrap();
    let output = bl(directory.path())
        .args(["run", "main.bl"])
        .output()
        .unwrap();
    let shown = text(&output);
    assert!(
        shown.contains("two() is missing an argument for 'b'"),
        "{shown}"
    );
    assert!(shown.contains("at line 4, column 9\n"), "{shown}");
    assert!(shown.contains("let r = m.two(1)"), "{shown}");
    assert!(!shown.contains("of mylib.bl"), "{shown}");
    assert!(shown.contains("help two"), "{shown}");

    // A call inside the module: the module's line.
    fs::write(
        directory.path().join("main.bl"),
        "import \"mylib.bl\" as m\nm.outer()\n",
    )
    .unwrap();
    let output = bl(directory.path())
        .args(["run", "main.bl"])
        .output()
        .unwrap();
    let shown = text(&output);
    assert!(shown.contains("at line 5, column 5 of mylib.bl"), "{shown}");
}
