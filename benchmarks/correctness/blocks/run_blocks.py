#!/usr/bin/env python3
"""Check the Python and R written beside the guides' BioLang examples.

Each *.txt file here pairs BioLang blocks from the guides on biolang.dev,
copied exactly from the page, with Python (BioPython where it has the function)
and R (Bioconductor where it has the function) that do the same thing. The site
shows a Python or R tab on a block only when that code passed here
(scripts/generate-equivalents.mjs).

How a block is compared. Each program runs in its own empty folder, and these
top-level lines are checked, in order, against BioLang's:

  - a line that states its value, `gc_content(seq)  # => 0.5`;
  - a print of one thing: `println(x)`, `print(x)`.

Everything else the programs print (a print of several things, R's cat(),
output from inside a loop) must be the same text, line for line. Values compare as JSON, numbers to nine
significant digits, sequences as their letters.

A program that reads data/<file> starts with the lines that download the file
from biolang.dev, the code the site shows, so the download is run too. The
`# =>` notes in the Python and R tabs are filled in from what the language
printed, so they cannot drift from the code.

File format:

    # comments, before the first entry only
    @page docs/bio/sequences.html
    === an-id
    --- biolang
    (the block, exactly as on the page)
    --- python
    ...
    --- r
    ...

Usage:
    python run_blocks.py [--bl PATH] [--python PATH] [--rscript PATH]
                         [--data-from DIR] [--json OUT] [--md OUT] [--only ID,...]
"""
from __future__ import annotations

import argparse
import glob
import json
import os
import re
import shutil
import subprocess
import sys
import tempfile

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, os.path.dirname(HERE))
from site_data import files_in, python_fetch, r_fetch  # noqa: E402

NOTE = re.compile(r"^(?P<expr>\S.*?)\s+# =>(?P<note>.*)$")
STATEMENT = {
    "biolang": re.compile(r"^(let|fn|for|if|while|import|#)\b|^[A-Za-z_]\w*\s*=[^=]"),
    "python": re.compile(r"^(import|from|def|for|if|while|with|class|#)\b|^[A-Za-z_][\w, .\[\]]*\s*=[^=]"),
    "r": re.compile(r"^(library|for|if|while|function|#)\b|<-"),
}
PRINT = {"biolang": "println", "python": "print", "r": "print"}

PY_HELPER = '''import json as _bl_json


def _bl_plain(value):
    try:
        from Bio.Seq import Seq, MutableSeq
        if isinstance(value, (Seq, MutableSeq)):
            return str(value)
    except ImportError:
        pass
    if hasattr(value, "tolist"):
        return value.tolist()
    if hasattr(value, "item") and not isinstance(value, (str, bytes)):
        return value.item()
    if isinstance(value, (list, tuple)):
        return [_bl_plain(v) for v in value]
    if isinstance(value, (set, frozenset)):
        return sorted(_bl_plain(v) for v in value)
    if isinstance(value, dict):
        return {str(k): _bl_plain(v) for k, v in value.items()}
    return value


def _bl_show(key, value):
    print("<<" + key)
    print(_bl_json.dumps(_bl_plain(value)))
    print("@@" + _bl_json.dumps(repr(value)))
    print(">>")
'''

R_HELPER = '''.bl_plain <- function(x) {
  if (methods::is(x, "XString") || methods::is(x, "XStringSet")) return(unname(as.character(x)))
  if (is.factor(x)) return(as.character(x))
  if (is.list(x) && !is.data.frame(x)) return(lapply(x, .bl_plain))
  x
}
.bl_show <- function(key, value) {
  cat("<<", key, "\\n", sep = "")
  cat(jsonlite::toJSON(.bl_plain(value), auto_unbox = TRUE, digits = NA), "\\n", sep = "")
  shown <- paste(utils::capture.output(print(value)), collapse = "\\n")
  cat("@@", jsonlite::toJSON(shown, auto_unbox = TRUE), "\\n", sep = "")
  cat(">>\\n")
}
'''


def load_entries(path: str) -> list[dict]:
    entries: list[dict] = []
    page = None
    entry = None
    section = None
    for raw in open(path, encoding="utf-8").read().splitlines():
        if entry is None and raw.startswith("@page "):
            page = raw[6:].strip()
            continue
        if raw.startswith("@page ") and section is None:
            page = raw[6:].strip()
            continue
        if raw.startswith("=== "):
            entry = {"id": raw[4:].strip(), "page": page, "file": os.path.basename(path),
                     "biolang": [], "python": [], "r": []}
            entries.append(entry)
            section = None
            continue
        if raw.startswith("--- ") and entry is not None:
            section = raw[4:].strip()
            if section not in ("biolang", "python", "r"):
                raise SystemExit(f"{path}: unknown section {section!r} in {entry['id']}")
            continue
        if raw.startswith("@page ") and entry is not None:
            page = raw[6:].strip()
            section = None
            continue
        if entry is None or section is None:
            continue  # the header comments
        entry[section].append(raw)
    for e in entries:
        for lang in ("biolang", "python", "r"):
            e[lang] = "\n".join(e[lang]).strip("\n")
        if not e["page"]:
            raise SystemExit(f"{path}: {e['id']} has no @page above it")
    return entries


def call_args(line: str, name: str) -> list[str] | None:
    """The arguments of a line that is exactly `name(...)`, maybe with a comment."""
    if not line.startswith(name + "("):
        return None
    depth, quote, args, start = 0, None, [], len(name) + 1
    i = len(name)
    while i < len(line):
        ch = line[i]
        if quote:
            if ch == "\\":
                i += 2
                continue
            if ch == quote:
                quote = None
        elif ch in "\"'":
            quote = ch
        elif ch in "([{":
            depth += 1
        elif ch in ")]}":
            depth -= 1
            if depth == 0:
                rest = line[i + 1:].strip()
                if rest and not rest.startswith("#"):
                    return None
                args.append(line[start:i].strip())
                return [a for a in args if a]
        elif ch == "," and depth == 1:
            args.append(line[start:i].strip())
            start = i + 1
        i += 1
    return None


def checks(code: str, lang: str) -> list[tuple[int, str, str]]:
    """The checked top-level lines: (index, kind, expression or call)."""
    out = []
    for i, line in enumerate(code.split("\n")):
        m = NOTE.match(line)
        if m and not STATEMENT[lang].search(m.group("expr")):
            expr = m.group("expr")
            # `x |> println()  # => v` and `print(x)  # => v` state x.
            piped = re.match(r"^(.*?)\s*\|>\s*println\(\)$", expr) if lang == "biolang" else None
            inner = call_args(expr, PRINT[lang])
            if piped:
                out.append((i, "print-note", piped.group(1)))
            elif inner is not None and len(inner) == 1:
                out.append((i, "print-note", inner[0]))
            else:
                out.append((i, "note", expr))
            continue
        args = call_args(line, PRINT[lang])
        if args is not None and len(args) == 1 and not re.match(r"^\w+\s*=", args[0]):
            out.append((i, "value", args[0]))
    return out


def instrument(code: str, lang: str) -> str:
    lines = code.split("\n")
    for k, (i, _kind, expr) in enumerate(checks(code, lang)):
        if lang == "biolang":
            lines[i] = f'println("<<{k}")\nprintln(json_stringify({expr}))\nprintln(">>")'
        elif lang == "python":
            lines[i] = f'_bl_show("{k}", {expr})'
        else:
            lines[i] = f'.bl_show("{k}", {expr})'
    return "\n".join(lines)


def parse(stdout: str) -> tuple[dict, dict, list[str]]:
    """Checked values, how each language printed them, and the other output."""
    values: dict[str, object] = {}
    shown: dict[str, str] = {}
    free: list[str] = []
    key = None
    buf: list[str] = []
    for line in stdout.splitlines():
        s = line.strip()
        if key is None and s.startswith("<<"):
            key, buf = s[2:], []
        elif key is not None and s == ">>":
            body = [b for b in buf if not b.startswith("@@")]
            note = [b for b in buf if b.startswith("@@")]
            try:
                values[key] = json.loads("\n".join(body))
            except json.JSONDecodeError:
                values[key] = "__UNPARSEABLE__"
            if note:
                shown[key] = json.loads(note[0][2:])
            key = None
        elif key is not None:
            buf.append(line)
        else:
            free.append(line.rstrip())
    while free and not free[-1]:
        free.pop()
    return values, shown, free


def equal(a, b) -> bool:
    if isinstance(a, bool) or isinstance(b, bool):
        return a == b
    if isinstance(a, (int, float)) and isinstance(b, (int, float)):
        return abs(a - b) <= 1e-9 * max(1.0, abs(a), abs(b))
    if isinstance(a, list) and isinstance(b, list):
        return len(a) == len(b) and all(equal(x, y) for x, y in zip(a, b))
    if isinstance(a, dict) and isinstance(b, dict):
        return a.keys() == b.keys() and all(equal(a[k], b[k]) for k in a)
    return a == b


def literal(value, lang: str) -> str:
    """A value written the way the language writes one."""
    if lang == "python":
        return repr(value)
    if isinstance(value, bool):
        return "TRUE" if value else "FALSE"
    if value is None:
        return "NULL"
    if isinstance(value, str):
        return json.dumps(value)
    if isinstance(value, (int, float)):
        return repr(value)
    if isinstance(value, list):
        return "c(" + ", ".join(literal(v, lang) for v in value) + ")"
    if isinstance(value, dict):
        return "list(" + ", ".join(f"{k} = {literal(v, lang)}" for k, v in value.items()) + ")"
    return str(value)


def with_notes(code: str, lang: str, shown: dict, values: dict) -> str:
    """The code as the site shows it: each `# =>` gives what the language printed.

    Output that runs over a line (R prints a DNAString on two) is written as a
    literal of the value instead; if that is too long as well, the note goes.
    """
    lines = code.split("\n")
    for k, (i, kind, _expr) in enumerate(checks(code, lang)):
        if kind not in ("note", "print-note"):
            continue
        text = shown.get(str(k))
        if text is None:
            continue
        if "\n" in text or len(text) > 80:
            text = literal(values.get(str(k)), lang)
        head = lines[i][: lines[i].index("# =>")]
        lines[i] = f"{head}# => {text}" if len(text) <= 80 else head.rstrip()
    return "\n".join(lines)


def run(cmd: list[str], cwd: str) -> subprocess.CompletedProcess:
    # Python on Windows writes stdout in the console code page unless told
    # otherwise, and fails on characters such as an arrow; output is read as
    # UTF-8 here, so ask every child for UTF-8.
    env = dict(os.environ, PYTHONUTF8="1", PYTHONIOENCODING="utf-8")
    return subprocess.run(cmd, capture_output=True, text=True, cwd=cwd, env=env,
                          encoding="utf-8", errors="replace")


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("--bl", default=os.environ.get("BIOLANG_CLI", "bl"))
    ap.add_argument("--python", default=sys.executable)
    ap.add_argument("--rscript", default="Rscript")
    ap.add_argument("--data-from", metavar="DIR",
                    help="put these files in data/ first instead of downloading them")
    ap.add_argument("--json", dest="json_out")
    ap.add_argument("--md", dest="md_out")
    ap.add_argument("--only", default="", help="comma-separated entry ids")
    ap.add_argument("--verbose", action="store_true")
    args = ap.parse_args()
    for name in ("bl", "python", "rscript", "data_from"):
        value = getattr(args, name)
        if value and (os.sep in value or "/" in value):
            setattr(args, name, os.path.abspath(value))

    entries = [e for path in sorted(glob.glob(os.path.join(HERE, "*.txt"))) for e in load_entries(path)]
    seen = set()
    for e in entries:
        if e["id"] in seen:
            raise SystemExit(f"duplicate entry id {e['id']}")
        seen.add(e["id"])
    only = {s.strip() for s in args.only.split(",") if s.strip()}
    if only:
        entries = [e for e in entries if e["id"] in only]

    results = []
    counts = {"python": [0, 0], "r": [0, 0]}
    print(f"=== Guide blocks ({len(entries)}) ===\n")
    for e in entries:
        work = {lang: tempfile.mkdtemp(prefix=f"bl-block-{lang}-") for lang in ("python", "r", "biolang")}
        if args.data_from:
            for folder in work.values():
                shutil.copytree(args.data_from, os.path.join(folder, "data"))
        fetch = {"python": python_fetch(files_in(e["python"])), "r": r_fetch(files_in(e["r"]))}
        display, values, free, errors = {}, {}, {}, {}

        for lang in ("python", "r"):
            if not e[lang]:
                continue
            body = "\n\n".join(part for part in (fetch[lang], e[lang]) if part)
            helper = PY_HELPER if lang == "python" else R_HELPER
            script = os.path.join(work[lang], "block.py" if lang == "python" else "block.R")
            with open(script, "w", encoding="utf-8", newline="\n") as h:
                h.write(helper + "\n" + instrument(body, lang) + "\n")
            cmd = [args.python, script] if lang == "python" else [args.rscript, script]
            proc = run(cmd, work[lang])
            values[lang], shown, free[lang] = parse(proc.stdout)
            errors[lang] = proc.stderr[-600:] if proc.returncode else ""
            display[lang] = with_notes(body, lang, shown, values[lang])

        # BioLang reads the files Python or R downloaded, or the --data-from copy.
        for lang in ("python", "r"):
            source = os.path.join(work[lang], "data")
            if os.path.isdir(source) and not os.path.isdir(os.path.join(work["biolang"], "data")):
                shutil.copytree(source, os.path.join(work["biolang"], "data"))
        script = os.path.join(work["biolang"], "block.bl")
        with open(script, "w", encoding="utf-8", newline="\n") as h:
            h.write(instrument(e["biolang"], "biolang") + "\n")
        proc = run([args.bl, "run", script], work["biolang"])
        values["biolang"], _, free["biolang"] = parse(proc.stdout)
        errors["biolang"] = proc.stderr[-600:] if proc.returncode else ""

        expected = len(checks(e["biolang"], "biolang"))
        bl_values = [values["biolang"].get(str(k), "__MISSING__") for k in range(expected)]
        verdicts, reasons = {}, {}
        for lang in ("python", "r"):
            if not e[lang]:
                verdicts[lang] = "SKIP"
                continue
            got = [values[lang].get(str(k), "__MISSING__") for k in range(len(values[lang]))]
            reason = ""
            if errors["biolang"]:
                reason = "BioLang failed"
            elif errors[lang]:
                reason = f"{lang} failed"
            elif expected == 0 and not free["biolang"]:
                reason = "nothing to compare: BioLang states no values and prints nothing"
            elif len(got) != expected:
                reason = f"{len(got)} checked lines, BioLang has {expected}"
            elif not all(equal(a, b) for a, b in zip(bl_values, got)):
                bad = next(k for k, (a, b) in enumerate(zip(bl_values, got)) if not equal(a, b))
                reason = f"line {bad + 1} of {expected} differs"
            elif free[lang] != free["biolang"]:
                reason = "other printed output differs"
            verdicts[lang] = "FAIL" if reason else "PASS"
            reasons[lang] = reason
            counts[lang][1 if reason else 0] += 1

        line = f"  {e['id']:<34}" + "".join(f" {lang}:{verdicts[lang]}" for lang in ("python", "r"))
        print(line)
        if "FAIL" in verdicts.values() or args.verbose:
            for lang, reason in reasons.items():
                if reason:
                    print(f"      {lang}: {reason}")
            print(f"      biolang={json.dumps(bl_values)[:400]}")
            for lang in ("python", "r"):
                if e[lang]:
                    got = [values[lang].get(str(k), "__MISSING__") for k in range(len(values[lang]))]
                    print(f"      {lang:<7}={json.dumps(got)[:400]}")
            for lang in ("biolang", "python", "r"):
                if free.get(lang):
                    print(f"      {lang} other output: {json.dumps(free[lang])[:300]}")
            for lang, err in errors.items():
                if err:
                    print(f"      {lang} stderr: {err.strip()[-400:]}")
        for folder in work.values():
            shutil.rmtree(folder, ignore_errors=True)

        results.append({
            "id": e["id"], "page": e["page"], "file": e["file"],
            "code": {"biolang": e["biolang"], "python": e["python"], "r": e["r"]},
            "display": {lang: display.get(lang, "") for lang in ("python", "r")},
            "values": {"biolang": bl_values,
                       "python": [values.get("python", {}).get(str(k)) for k in range(expected)],
                       "r": [values.get("r", {}).get(str(k)) for k in range(expected)]},
            "vs_python": verdicts["python"], "vs_r": verdicts["r"],
        })

    print(f"\n  vs Python: {counts['python'][0]} passed, {counts['python'][1]} failed")
    print(f"  vs R:      {counts['r'][0]} passed, {counts['r'][1]} failed")
    if args.json_out:
        with open(args.json_out, "w", encoding="utf-8", newline="\n") as h:
            json.dump({"blocks": results}, h, indent=2)
            h.write("\n")
    if args.md_out:
        rows = ["# Guide blocks: BioLang against Python and R", "",
                "Each guide block below was run in BioLang, Python and R, and every checked line",
                "compared (see `blocks/run_blocks.py`). The site shows a Python or R tab only on a pass.", "",
                "| Block | Page | Python | R |", "|---|---|---|---|"]
        rows += [f"| {r['id']} | {r['page']} | {r['vs_python']} | {r['vs_r']} |" for r in results]
        with open(args.md_out, "w", encoding="utf-8", newline="\n") as h:
            h.write("\n".join(rows) + "\n")
    return 1 if counts["python"][1] or counts["r"][1] else 0


if __name__ == "__main__":
    raise SystemExit(main())
