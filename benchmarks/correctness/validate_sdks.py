#!/usr/bin/env python3
"""Correctness through the SDKs: the same tasks as validate.sh, with BioLang
reached from Python, R, C#, Go, Dart and Rust instead of through `bl`.

  python_sdk/<task>.py  BioPython, pandas and plain Python, with the BioLang
                        Python package doing part of the work. Compared with
                        python/<task>.py, which uses no BioLang at all.
  r_sdk/<task>.R        Bioconductor and base R with the BioLang R package.
                        Compared with r/<task>.R, or python/<task>.py where a
                        task has no R version.
  dotnet, go, dart      biolang/<task>.bl, run through that SDK by the small
                        program in sdk_runners/, compared with
                        python/<task>.py.
  rust                  the same, through the biolang crate's run_bl example
                        (sdk/rust/examples/run_bl.rs), in-process.

Outputs are compared as validate.sh compares them: floats to 1e-6, integers
and strings exactly. Run from anywhere; tasks run in benchmarks/, where
data/ is (python ../generate_data.py makes it).

  python validate_sdks.py --sdk python,r,dotnet,go,dart,rust
      [--python PATH] [--rscript PATH]
      [--dotnet-runner CMD] [--go-runner CMD] [--dart-runner CMD] [--rust-runner CMD]
      [--json OUT] [--md OUT]

--python must have BioPython, pandas and the biolang package; --rscript
Biostrings, GenomicRanges, pwalign, jsonlite and biolang. For .NET and Go,
BIOLANG_LIBRARY must name the C library; Dart uses it too when set; Rust
needs none, as the crate builds the engine in. By
default the programs in sdk_runners/ are built once and run for each task;
a --<sdk>-runner command replaces that (split on spaces, run in benchmarks/,
given the script's path as its last argument).
"""
from __future__ import annotations

import argparse
import hashlib
import json
import os
import shlex
import shutil
import subprocess
import sys
import tempfile
import time

HERE = os.path.dirname(os.path.abspath(__file__))
BENCH = os.path.dirname(HERE)
ROOT = os.path.dirname(BENCH)

TASKS = ["gc_content", "kmer_count", "vcf_filter", "reverse_complement", "translate",
         "csv_groupby", "gff_features", "sequence_stats", "bed_intervals", "edit_distance",
         "alignment", "diversity", "hardy_weinberg", "peptide_mass"]

RUNNERS_DIR = os.path.join(HERE, "sdk_runners")
RUNNERS = ("dotnet", "go", "dart", "rust")


def prepare_runner(sdk: str, build_dir: str) -> tuple[list[str], str]:
    """Builds sdk_runners/<sdk> once: the command to run a script with (the
    script's path is appended) and the folder to run it in."""
    source = os.path.join(RUNNERS_DIR, sdk)
    if sdk == "dotnet":
        out = os.path.join(build_dir, "dotnet")
        subprocess.run(["dotnet", "build", "-c", "Release", "-o", out, "--nologo", "-v", "q", source],
                       check=True, stdout=subprocess.DEVNULL)
        return ["dotnet", os.path.join(out, "RunBl.dll")], BENCH
    if sdk == "go":
        exe = os.path.join(build_dir, "run_bl" + (".exe" if os.name == "nt" else ""))
        subprocess.run(["go", "build", "-o", exe, "."], cwd=source, check=True)
        return [exe], BENCH
    if sdk == "rust":
        # The crate's own example, built in the workspace's target folder.
        subprocess.run(["cargo", "build", "-p", "biolang", "--example", "run_bl"], cwd=ROOT, check=True)
        target = os.environ.get("CARGO_TARGET_DIR") or os.path.join(ROOT, "target")
        exe = os.path.join(target, "debug", "examples", "run_bl" + (".exe" if os.name == "nt" else ""))
        return [exe], BENCH
    # `dart build cli` runs the package's build hook, which bundles the
    # library beside the program (used when BIOLANG_LIBRARY is not set).
    # `dart run` would rerun the hooks for every task and print about it.
    # On Windows `dart` is a .bat file, which only a shell starts.
    out = os.path.join(build_dir, "dart")
    for step in (["dart", "pub", "get"], ["dart", "build", "cli", "-o", out]):
        subprocess.run(step, cwd=source, check=True, stdout=subprocess.DEVNULL,
                       shell=os.name == "nt")
    exe = os.path.join(out, "bundle", "bin", "run_bl" + (".exe" if os.name == "nt" else ""))
    return [exe], BENCH


def compare(a, b, path="", tol=1e-6) -> list[str]:
    """validate.sh's comparison: floats within tol, everything else exact."""
    if type(a) is not type(b):
        if isinstance(a, (int, float)) and isinstance(b, (int, float)) \
                and not isinstance(a, bool) and not isinstance(b, bool):
            diff = abs(float(a) - float(b))
            return [f"{path}: {a} vs {b} (diff={diff:.2e})"] if diff > tol else []
        return [f"{path}: type {type(a).__name__} vs {type(b).__name__}"]
    if isinstance(a, dict):
        errs = []
        for k in sorted(set(a) | set(b)):
            if k not in a:
                errs.append(f"{path}.{k}: missing in the SDK's output")
            elif k not in b:
                errs.append(f"{path}.{k}: not in the reference")
            else:
                errs += compare(a[k], b[k], f"{path}.{k}", tol)
        return errs
    if isinstance(a, list):
        if len(a) != len(b):
            return [f"{path}: length {len(a)} vs {len(b)}"]
        errs = []
        for i, (x, y) in enumerate(zip(a, b)):
            errs += compare(x, y, f"{path}[{i}]", tol)
        return errs
    if isinstance(a, float):
        diff = abs(a - b)
        return [f"{path}: {a} vs {b} (diff={diff:.2e})"] if diff > tol else []
    return [] if a == b else [f"{path}: {str(a)[:60]} vs {str(b)[:60]}"]


def run_json(cmd: list[str], cwd: str = BENCH) -> tuple[object | None, str, float]:
    """Runs cmd (in benchmarks/ unless told otherwise) and parses its stdout
    as JSON."""
    start = time.time()
    proc = subprocess.run(cmd, cwd=cwd, capture_output=True, text=True, encoding="utf-8")
    took = time.time() - start
    if proc.returncode != 0:
        return None, (proc.stderr or proc.stdout)[-600:], took
    try:
        return json.loads(proc.stdout), "", took
    except json.JSONDecodeError as e:
        return None, f"output is not JSON ({e}): {proc.stdout[:200]!r}", took


def digest(value) -> str:
    canonical = json.dumps(value, sort_keys=True, separators=(",", ":"))
    return hashlib.sha256(canonical.encode()).hexdigest()[:16]


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    ap.add_argument("--sdk", default="python,r,dotnet,go,dart,rust")
    ap.add_argument("--python", default=sys.executable)
    ap.add_argument("--rscript", default="Rscript")
    for name in RUNNERS:
        ap.add_argument(f"--{name}-runner", help=f"command to run a script through {name}")
    ap.add_argument("--task", action="append", help="run only this task (repeatable)")
    ap.add_argument("--json", dest="json_out")
    ap.add_argument("--md", dest="md_out")
    args = ap.parse_args()

    sdks = [s.strip() for s in args.sdk.split(",") if s.strip()]
    unknown = set(sdks) - {"python", "r", *RUNNERS}
    if unknown:
        ap.error(f"unknown SDK: {', '.join(sorted(unknown))}")
    tasks = args.task or TASKS
    if not os.path.exists(os.path.join(BENCH, "data", "sequences.fa")):
        print("benchmarks/data is missing: run python benchmarks/generate_data.py")
        return 2

    references: dict[tuple[str, str], tuple[object | None, str]] = {}
    build_dir = tempfile.mkdtemp(prefix="bl-sdk-runners-")
    runners: dict[str, tuple[list[str], str]] = {}
    for sdk in sdks:
        if sdk in RUNNERS:
            given = getattr(args, f"{sdk}_runner")
            if given:
                runners[sdk] = (shlex.split(given, posix=os.name != "nt"), BENCH)
            else:
                print(f"building the {sdk} runner...")
                runners[sdk] = prepare_runner(sdk, build_dir)

    def reference(lang: str, task: str):
        if (lang, task) not in references:
            if lang == "r":
                got, err, _ = run_json([args.rscript, os.path.join(HERE, "r", f"{task}.R")])
            else:
                got, err, _ = run_json([args.python, os.path.join(HERE, "python", f"{task}.py")])
            references[(lang, task)] = (got, err)
        return references[(lang, task)]

    results = []
    failed = 0
    print("=== Correctness through the SDKs ===")
    for sdk in sdks:
        print(f"\n--- {sdk} ---")
        for task in tasks:
            if sdk == "python":
                script = os.path.join(HERE, "python_sdk", f"{task}.py")
                cmd = [args.python, script]
                ref_lang = "python"
            elif sdk == "r":
                script = os.path.join(HERE, "r_sdk", f"{task}.R")
                cmd = [args.rscript, script]
                ref_lang = "r" if os.path.exists(os.path.join(HERE, "r", f"{task}.R")) else "python"
            else:
                script = os.path.join(HERE, "biolang", f"{task}.bl")
                cmd = runners[sdk][0] + [script]
                ref_lang = "python"
            row = {"sdk": sdk, "task": task, "reference": f"{ref_lang}/{task}"}
            if not os.path.exists(script):
                row["verdict"] = "MISSING"
                failed += 1
                print(f"  {task:22} MISSING {os.path.relpath(script, HERE)}")
                results.append(row)
                continue
            ref, ref_err = reference(ref_lang, task)
            if ref is None:
                row["verdict"] = "NO-REFERENCE"
                failed += 1
                print(f"  {task:22} the reference failed: {ref_err.strip()[-300:]}")
                results.append(row)
                continue
            got, err, took = run_json(cmd, runners[sdk][1] if sdk in runners else BENCH)
            row["seconds"] = round(took, 2)
            if got is None:
                row["verdict"] = "ERROR"
                row["error"] = err.strip()
                failed += 1
                print(f"  {task:22} ERROR\n      {err.strip()[-400:]}")
            else:
                diffs = compare(got, ref)
                row["sha256"] = digest(got)
                row["reference_sha256"] = digest(ref)
                if diffs:
                    row["verdict"] = "FAIL"
                    row["diffs"] = diffs[:10]
                    failed += 1
                    print(f"  {task:22} FAIL")
                    for d in diffs[:10]:
                        print(f"      {d}")
                else:
                    row["verdict"] = "PASS"
                    print(f"  {task:22} PASS  ({took:.1f} s)")
            results.append(row)

    shutil.rmtree(build_dir, ignore_errors=True)
    print("\n=== Summary ===")
    for sdk in sdks:
        mine = [r for r in results if r["sdk"] == sdk]
        ok = sum(r["verdict"] == "PASS" for r in mine)
        print(f"  {sdk:7} {ok} of {len(mine)} agree with the reference")

    if args.json_out:
        with open(args.json_out, "w", encoding="utf-8") as h:
            json.dump({"tolerance": 1e-6, "results": results}, h, indent=2)
    if args.md_out:
        lines = ["# Correctness through the SDKs", "",
                 "Each task's output through an SDK, compared with a reference that uses no",
                 "BioLang (BioPython or plain Python; Bioconductor or base R): floats to 1e-6,",
                 "integers and strings exactly. The digest is a SHA-256 of the canonical JSON;",
                 "equal digests mean identical values.", "",
                 "| SDK | Task | Reference | Verdict | Digest | Seconds |",
                 "|---|---|---|---|---|---|"]
        for r in results:
            lines.append(f"| {r['sdk']} | {r['task']} | {r['reference']} | {r['verdict']} | "
                         f"`{r.get('sha256', '-')}` | {r.get('seconds', '-')} |")
        lines.append("")
        with open(args.md_out, "w", encoding="utf-8", newline="\n") as h:
            h.write("\n".join(lines))
    return 1 if failed else 0


if __name__ == "__main__":
    sys.exit(main())
