#!/usr/bin/env python3
"""Run the one-liner correctness cases across BioLang, Python and R.

The task-per-file layout in the directory above is right for things that need
real data and twenty lines of setup. It is the wrong shape for "does mean()
agree with statistics.mean()" — three files per builtin would mean six hundred
files to cover the two hundred or so builtins that have equivalents at all.

So the cases live in cases.tsv, one row per behaviour, and this generates a
single script per language. Each case is wrapped so one failure reports itself
without taking the rest of the batch down.

With --sdk python,r it also runs every case's BioLang expression through the
Python and R packages (`bl.eval(...)`, `bl_eval(...)`), so the value comes
back as a Python or R value, and compares that with the same reference. That
checks the SDKs' conversions as well as the engine. The Python package must be
installed for --python, and the R package for --rscript.

Usage:
    python run_oneliners.py [--bl PATH] [--python PATH] [--rscript PATH]
                            [--sdk python,r] [--json OUT] [--verbose]
"""
from __future__ import annotations

import argparse
import json
import os
import shutil
import subprocess
import sys
import tempfile

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, os.path.dirname(HERE))
from site_data import files_in, python_fetch, r_fetch  # noqa: E402
CASES = os.path.join(HERE, "cases.tsv")

PY_PREAMBLE = '''import io, json, math, statistics
from Bio import SeqIO
from Bio.Seq import Seq
from Bio.SeqUtils import GC_skew, gc_fraction, nt_search
from Bio.SeqUtils import MeltingTemp as mt
from Bio import motifs
from Bio.Align import PairwiseAligner
from scipy import stats


def levenshtein(a, b):
    """Edit distance by dynamic programming.

    Python has no Levenshtein in the standard library, and three of these cases
    previously used the expected number as the "reference" - which compares
    BioLang against a constant somebody typed, not against another
    implementation. BioLang uses Myers' bit-parallel algorithm, so this plain DP
    table is a genuinely different route to the same definition.
    """
    prev = list(range(len(b) + 1))
    for i, ca in enumerate(a, 1):
        cur = [i]
        for j, cb in enumerate(b, 1):
            cur.append(min(prev[j] + 1, cur[j - 1] + 1, prev[j - 1] + (ca != cb)))
        prev = cur
    return prev[-1]
'''

R_PREAMBLE = """suppressPackageStartupMessages(library(Biostrings))
suppressPackageStartupMessages(library(GenomicRanges))
suppressPackageStartupMessages(library(jsonlite))
"""


def load_cases(path: str) -> list[dict]:
    rows: list[dict] = []
    with open(path, encoding="utf-8") as handle:
        header = None
        for line in handle:
            line = line.rstrip("\n")
            if not line.strip() or line.lstrip().startswith("#"):
                continue
            parts = line.split("\t")
            if header is None:
                header = parts
                continue
            row = dict(zip(header, parts))
            if row.get("name") and row.get("biolang"):
                rows.append(row)
    return rows


def gen_biolang(cases: list[dict]) -> str:
    out = []
    for c in cases:
        # try/catch per case: an unknown builtin or a type error reports itself
        # as one failing row instead of aborting the script.
        # json_stringify pretty-prints, so a list or record spans several lines.
        # Each value is delimited rather than put on one line with its name.
        out.append("try {")
        out.append(f'  println("<<{c["name"]}")')
        out.append(f"  println(json_stringify({c['biolang']}))")
        out.append('  println(">>")')
        out.append("} catch e {")
        out.append(f'  println("<<{c["name"]}")')
        out.append('  println("\\"__ERROR__\\"")')
        out.append('  println(">>")')
        out.append("}")
    return "\n".join(out) + "\n"


def gen_python(cases: list[dict]) -> str:
    out = [PY_PREAMBLE, python_fetch(files_in(*(c["python"] for c in cases)))]
    for c in cases:
        out.append("try:")
        out.append(f"    print('<<' + {json.dumps(c['name'])}); print(json.dumps({c['python']})); print('>>')")
        out.append("except Exception:")
        out.append(f"    print('<<' + {json.dumps(c['name'])}); print('\"__ERROR__\"'); print('>>')")
    return "\n".join(out) + "\n"


def gen_r(cases: list[dict]) -> str:
    out = [R_PREAMBLE, r_fetch(files_in(*(c.get("r") or "" for c in cases)))]
    for c in cases:
        expr = (c.get("r") or "").strip()
        if not expr:
            continue
        # auto_unbox keeps scalars as scalars rather than one-element arrays,
        # which is how the other two languages emit them.
        out.append("tryCatch({")
        out.append(f'  cat("<<{c["name"]}\\n"); cat(toJSON({expr}, auto_unbox = TRUE, digits = 12)); cat("\\n>>\\n")')
        out.append("}, error = function(e) {")
        out.append(f'  cat("<<{c["name"]}\\n\\"__ERROR__\\"\\n>>\\n")')
        out.append("})")
    return "\n".join(out) + "\n"


PY_SDK_PREAMBLE = '''import json
import biolang as bl


def plain(value):
    """A BioLang value as JSON-ready Python: sequences as their letters."""
    if isinstance(value, (bl.DNA, bl.RNA, bl.Protein)):
        return str(value)
    if isinstance(value, (list, tuple)):
        return [plain(v) for v in value]
    if isinstance(value, dict):
        return {k: plain(v) for k, v in value.items()}
    if isinstance(value, bl.Table):
        return value.to_dicts()
    return value
'''

R_SDK_PREAMBLE = """suppressPackageStartupMessages(library(biolang))
suppressPackageStartupMessages(library(jsonlite))
plain <- function(x) {
  if (inherits(x, c("bl_dna", "bl_rna", "bl_protein"))) return(as.character(unclass(x)))
  if (inherits(x, c("bl_set", "bl_tuple"))) x <- unclass(x)
  if (is.list(x) && !is.data.frame(x)) return(lapply(x, plain))
  x
}
"""


def gen_python_sdk(cases: list[dict]) -> str:
    out = [PY_SDK_PREAMBLE]
    for c in cases:
        out.append("try:")
        out.append(f"    v = plain(bl.eval({json.dumps(c['biolang'])}))")
        out.append(f"    print('<<' + {json.dumps(c['name'])}); print(json.dumps(v)); print('>>')")
        out.append("except Exception:")
        out.append(f"    print('<<' + {json.dumps(c['name'])}); print('\"__ERROR__\"'); print('>>')")
    return "\n".join(out) + "\n"


def gen_r_sdk(cases: list[dict]) -> str:
    out = [R_SDK_PREAMBLE]
    for c in cases:
        if not (c.get("r") or "").strip():
            continue
        out.append("tryCatch({")
        out.append(f"  v <- plain(bl_eval({json.dumps(c['biolang'])}))")
        out.append(f'  cat("<<{c["name"]}\\n"); cat(toJSON(v, auto_unbox = TRUE, digits = 12)); cat("\\n>>\\n")')
        out.append("}, error = function(e) {")
        out.append(f'  cat("<<{c["name"]}\\n\\"__ERROR__\\"\\n>>\\n")')
        out.append("})")
    return "\n".join(out) + "\n"


def verdict(value, reference, expect_differ: bool) -> str:
    """PASS when the two agree; for a case recorded as a known convention
    difference, DIFFER while they disagree and FAIL once they agree."""
    agrees = equal(value, reference) and value != "__ERROR__"
    if expect_differ:
        return "DIFFER" if not agrees else "FAIL"
    return "PASS" if agrees else "FAIL"


def run(cmd: list[str], cwd: str) -> dict[str, object]:
    proc = subprocess.run(cmd, capture_output=True, text=True, cwd=cwd)
    values: dict[str, object] = {}
    current: str | None = None
    buf: list[str] = []
    for line in proc.stdout.splitlines():
        stripped = line.strip()
        if stripped.startswith("<<"):
            current, buf = stripped[2:].strip(), []
            continue
        if stripped == ">>" and current is not None:
            raw = "\n".join(buf).strip()
            try:
                values[current] = json.loads(raw)
            except json.JSONDecodeError:
                values[current] = f"__UNPARSEABLE__ {raw[:40]}"
            current, buf = None, []
            continue
        if current is not None:
            buf.append(line)
    return {"values": values, "stderr": proc.stderr[-400:], "code": proc.returncode}


def equal(a, b, tol: float = 1e-9) -> bool:
    if isinstance(a, bool) or isinstance(b, bool):
        return a == b
    if isinstance(a, (int, float)) and isinstance(b, (int, float)):
        return abs(float(a) - float(b)) <= tol
    if isinstance(a, list) and isinstance(b, list):
        return len(a) == len(b) and all(equal(x, y, tol) for x, y in zip(a, b))
    return a == b


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("--bl", default=os.environ.get("BIOLANG_CLI", "bl"))
    ap.add_argument("--python", default=sys.executable)
    ap.add_argument("--rscript", default="Rscript")
    ap.add_argument("--json", dest="json_out")
    ap.add_argument("--md", dest="md_out")
    ap.add_argument("--sdk", default="",
                    help="comma-separated SDKs to run the cases through as well: python, r")
    ap.add_argument("--verbose", action="store_true")
    ap.add_argument("--data-from", metavar="DIR",
                    help="put these files in data/ first instead of downloading them "
                         "(a website checkout's books/data, before it is deployed)")
    args = ap.parse_args()
    # Each case runs in a temporary folder, so a program given as a path
    # (target/debug/bl) has to be made absolute; a bare name is found on PATH.
    for name in ("bl", "python", "rscript"):
        value = getattr(args, name)
        if os.sep in value or "/" in value:
            setattr(args, name, os.path.abspath(value))

    cases = load_cases(CASES)
    has_r = shutil.which(args.rscript) is not None
    sdks = {s.strip() for s in args.sdk.split(",") if s.strip()}
    unknown = sdks - {"python", "r"}
    if unknown:
        ap.error(f"unknown SDK: {', '.join(sorted(unknown))}")
    if "r" in sdks and not has_r:
        ap.error("--sdk r needs Rscript")

    tmp = tempfile.mkdtemp(prefix="bl-oneliners-")
    # Cases that read files name them as data/<file>, as the guides do. The
    # Python and R scripts start by downloading them from biolang.dev, the code
    # the site shows, and each runs in its own empty folder so that download
    # really happens. BioLang and the packages then read Python's copy.
    r_tmp = tempfile.mkdtemp(prefix="bl-oneliners-r-")
    if args.data_from:
        for folder in (tmp, r_tmp):
            shutil.copytree(args.data_from, os.path.join(folder, "data"))
    bl_file = os.path.join(tmp, "cases.bl")
    py_file = os.path.join(tmp, "cases.py")
    r_file = os.path.join(r_tmp, "cases.R")
    with open(bl_file, "w", encoding="utf-8", newline="\n") as h:
        h.write(gen_biolang(cases))
    with open(py_file, "w", encoding="utf-8", newline="\n") as h:
        h.write(gen_python(cases))
    with open(r_file, "w", encoding="utf-8", newline="\n") as h:
        h.write(gen_r(cases))

    py = run([args.python, py_file], tmp)
    r = run([args.rscript, r_file], r_tmp) if has_r else {"values": {}, "stderr": "", "code": 0}
    bl = run([args.bl, "run", bl_file], tmp)
    sdk_runs = {}
    if "python" in sdks:
        path = os.path.join(tmp, "cases_sdk.py")
        with open(path, "w", encoding="utf-8", newline="\n") as h:
            h.write(gen_python_sdk(cases))
        sdk_runs["python"] = run([args.python, path], tmp)
    if "r" in sdks:
        path = os.path.join(tmp, "cases_sdk.R")
        with open(path, "w", encoding="utf-8", newline="\n") as h:
            h.write(gen_r_sdk(cases))
        sdk_runs["r"] = run([args.rscript, path], tmp)
    for name, got in sdk_runs.items():
        if not got["values"]:
            print(f"The {name} SDK produced nothing. stderr:\n{got['stderr']}")
            return 1

    print(f"=== One-liner correctness ({len(cases)} cases) ===\n")
    results = []
    counts = {"py_pass": 0, "py_fail": 0, "r_pass": 0, "r_fail": 0, "r_skip": 0}
    for name in sdk_runs:
        counts[f"{name}_sdk_pass"] = 0
        counts[f"{name}_sdk_fail"] = 0

    for c in cases:
        name = c["name"]
        b = bl["values"].get(name, "__MISSING__")
        p = py["values"].get(name, "__MISSING__")
        # A case marked expect=differ documents a known convention difference.
        # It is not a failure — but it *is* a failure if it starts agreeing,
        # because then the note is stale and should be removed.
        expect_differ = (c.get("expect") or "").strip() == "differ"
        agrees = equal(b, p) and b != "__ERROR__"
        if expect_differ:
            verdict_py = "DIFFER" if not agrees else "FAIL"
        else:
            verdict_py = "PASS" if agrees else "FAIL"
        counts["py_pass" if verdict_py in ("PASS", "DIFFER") else "py_fail"] += 1

        rv = (c.get("r") or "").strip()
        if not rv or not has_r:
            verdict_r = "SKIP"
            counts["r_skip"] += 1
        else:
            rval = r["values"].get(name, "__MISSING__")
            r_agrees = equal(b, rval) and b != "__ERROR__"
            if expect_differ:
                verdict_r = "DIFFER" if not r_agrees else "FAIL"
            else:
                verdict_r = "PASS" if r_agrees else "FAIL"
            counts["r_pass" if verdict_r in ("PASS", "DIFFER") else "r_fail"] += 1

        row = {"name": name, "category": c.get("category", ""),
               "biolang": b, "python": p,
               "r": r["values"].get(name) if rv and has_r else None,
               "vs_python": verdict_py, "vs_r": verdict_r,
               # The code these verdicts are for. The site shows a case's
               # Python and R only while this still matches cases.tsv, so an
               # edited row is not shown under an older row's verdict.
               "code": {"biolang": c["biolang"], "python": c["python"], "r": rv}}
        # The download lines the site puts above a pane that reads files: the
        # same code the scripts above began with.
        fetch = {"python": python_fetch(files_in(c["python"])), "r": r_fetch(files_in(rv))}
        if any(fetch.values()):
            row["fetch"] = fetch

        # Through an SDK: the Python package against the Python reference,
        # the R package against the R reference.
        sdk_ok = True
        for sdk, got in sdk_runs.items():
            reference = p if sdk == "python" else r["values"].get(name, "__MISSING__")
            if sdk == "r" and not rv:
                row[f"{sdk}_sdk"], row[f"{sdk}_sdk_vs"] = None, "SKIP"
                continue
            value = got["values"].get(name, "__MISSING__")
            v = verdict(value, reference, expect_differ)
            row[f"{sdk}_sdk"], row[f"{sdk}_sdk_vs"] = value, v
            ok_here = v in ("PASS", "DIFFER")
            counts[f"{sdk}_sdk_pass" if ok_here else f"{sdk}_sdk_fail"] += 1
            sdk_ok = sdk_ok and ok_here
        results.append(row)

        ok = verdict_py in ("PASS", "DIFFER") and verdict_r in ("PASS", "SKIP", "DIFFER") and sdk_ok
        flag = "" if ok else "  <-"
        if args.verbose or flag:
            through = "".join(f" {s}-sdk:{row[f'{s}_sdk_vs']:4}" for s in sdk_runs)
            print(f"  {name:30} py:{verdict_py:4} r:{verdict_r:4}{through}{flag}")
            if flag:
                print(f"      bl={b!r}")
                print(f"      py={p!r}")
                if rv and has_r:
                    print(f"      r ={r['values'].get(name)!r}")
                for s in sdk_runs:
                    print(f"      {s}-sdk={row[f'{s}_sdk']!r}")

    print()
    print(f"  vs Python: {counts['py_pass']} passed, {counts['py_fail']} failed")
    if has_r:
        print(f"  vs R:      {counts['r_pass']} passed, {counts['r_fail']} failed, {counts['r_skip']} skipped")
    else:
        print("  vs R:      Rscript not found, skipped")
    for s in sdk_runs:
        label = "Python" if s == "python" else "R"
        print(f"  {label} SDK vs {label}: {counts[f'{s}_sdk_pass']} passed, {counts[f'{s}_sdk_fail']} failed")

    if args.json_out:
        with open(args.json_out, "w", encoding="utf-8") as h:
            json.dump({"cases": len(cases), "counts": counts, "results": results}, h, indent=2)

    if args.md_out:
        # A verdict alone is not evidence. Show what each language returned so a
        # reader can check the comparison rather than take the word PASS for it.
        def fmt(v):
            if v is None:
                return "-"
            t = json.dumps(v)
            return "`" + (t if len(t) <= 60 else t[:60] + "...") + "`"
        lines = ["# One-liner correctness", "",
                 f"{len(cases)} cases. Values are compared as JSON: floats to 1e-9, "
                 "integers and strings exactly.", "",
                 "`DIFFER` marks a known convention difference, recorded on purpose; "
                 "such a case fails if it ever starts agreeing.", "",
                 "| Case | Category | BioLang | Python | R | vs Py | vs R |"
                 + "".join(f" {s} SDK | vs |" for s in sdk_runs),
                 "|---|---|---|---|---|---|---|" + "---|---|" * len(sdk_runs)]
        for r in results:
            lines.append(f"| {r['name']} | {r['category']} | {fmt(r['biolang'])} | "
                         f"{fmt(r['python'])} | {fmt(r['r'])} | {r['vs_python']} | {r['vs_r']} |"
                         + "".join(f" {fmt(r[f'{s}_sdk'])} | {r[f'{s}_sdk_vs']} |" for s in sdk_runs))
        lines += ["", f"vs Python: {counts['py_pass']} passed, {counts['py_fail']} failed",
                  "", f"vs R: {counts['r_pass']} passed, {counts['r_fail']} failed, "
                  f"{counts['r_skip']} skipped", ""]
        for s in sdk_runs:
            lines += [f"{s} SDK: {counts[f'{s}_sdk_pass']} passed, {counts[f'{s}_sdk_fail']} failed", ""]
        with open(args.md_out, "w", encoding="utf-8", newline=chr(10)) as h:
            h.write(chr(10).join(lines))

    if bl["code"] != 0 and not bl["values"]:
        print(f"\nBioLang produced nothing. stderr:\n{bl['stderr']}")
    sdk_failed = any(counts[f"{s}_sdk_fail"] for s in sdk_runs)
    return 1 if counts["py_fail"] or counts["r_fail"] or sdk_failed else 0


if __name__ == "__main__":
    sys.exit(main())
