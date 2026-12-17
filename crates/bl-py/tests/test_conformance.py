"""The cases every SDK runs (sdk/conformance/cases.json), through Python values.

Wire values in a case become Python values (``{"$dna": "AC"}`` is
``DNA("AC")``), results become wire values again, and the comparison is
strict about types: ``6`` and ``6.0`` differ, as they do in BioLang.
"""

import contextlib
import io
import json
import re
import math
import pathlib
import unittest

import biolang as bl

CASES = pathlib.Path(__file__).resolve().parents[3] / "sdk" / "conformance" / "cases.json"


def from_wire(value):
    if isinstance(value, list):
        return [from_wire(v) for v in value]
    if isinstance(value, dict):
        tags = [k for k in value if k.startswith("$")]
        if not tags:
            return {k: from_wire(v) for k, v in value.items()}
        (tag, body), = value.items()
        if tag == "$dna":
            return bl.DNA(body)
        if tag == "$rna":
            return bl.RNA(body)
        if tag == "$protein":
            return bl.Protein(body)
        if tag == "$set":
            return set(from_wire(body))
        if tag == "$tuple":
            return tuple(from_wire(body))
        if tag == "$table":
            return bl.Table(body["columns"], from_wire(body["rows"]))
        if tag == "$matrix":
            return bl.Matrix(body["nrow"], body["ncol"], from_wire(body["data"]),
                             body.get("row_names"), body.get("col_names"), body.get("levels"))
        if tag == "$float":
            return float({"NaN": "nan", "Infinity": "inf", "-Infinity": "-inf"}[body])
        if tag == "$record":
            return {k: from_wire(v) for k, v in body.items()}
        raise ValueError(f"no Python value for the tag {tag}")
    return value


def to_wire(value):
    if isinstance(value, float) and not math.isfinite(value):
        return {"$float": "NaN" if value != value else ("Infinity" if value > 0 else "-Infinity")}
    if isinstance(value, bl.DNA):
        return {"$dna": value.seq}
    if isinstance(value, bl.RNA):
        return {"$rna": value.seq}
    if isinstance(value, bl.Protein):
        return {"$protein": value.seq}
    if isinstance(value, bl.Table):
        return {"$table": {"columns": value.columns, "rows": [to_wire(r) for r in value.rows]}}
    if isinstance(value, bl.Matrix):
        kept = {k: getattr(value, k) for k in ("row_names", "col_names", "levels")}
        return {"$matrix": {"nrow": value.nrow, "ncol": value.ncol, "data": to_wire(value.data),
                            **{k: v for k, v in kept.items() if v is not None}}}
    if isinstance(value, (set, frozenset)):
        return {"$set": sorted((to_wire(v) for v in value), key=json.dumps)}
    if isinstance(value, tuple):
        return {"$tuple": [to_wire(v) for v in value]}
    if isinstance(value, list):
        return [to_wire(v) for v in value]
    if isinstance(value, dict):
        return {k: to_wire(v) for k, v in value.items()}
    return value


def same(got, expected):
    """Equal as JSON, with Int and Float kept apart and sets unordered."""
    if isinstance(expected, dict) and set(expected) == {"$set"} and isinstance(got, dict):
        return set(got) == {"$set"} and same(got["$set"], sorted(expected["$set"], key=json.dumps))
    if type(got) is not type(expected):
        return False
    if isinstance(expected, list):
        return len(got) == len(expected) and all(same(g, e) for g, e in zip(got, expected))
    if isinstance(expected, dict):
        return got.keys() == expected.keys() and all(same(got[k], expected[k]) for k in expected)
    return got == expected


def package_function(name):
    """The function of a bundled package's module that a call step's name
    (``__bl_apis.ncbi_gene``) calls by its private name, or None."""
    alias, _, function = name.partition(".")
    package = (
        re.sub(r"_(.)", lambda m: "_" if m[1] == "_" else "-", alias[len("__bl_"):])
        if alias.startswith("__bl_") else None
    )
    if package not in bl._packages.PACKAGES or not function:
        return None
    return getattr(getattr(bl, package), function, None)


class PackageAliases(unittest.TestCase):
    def test_each_package_has_an_alias_of_its_own(self):
        names = json.loads(CASES.read_text(encoding="utf-8"))["package_aliases"]["names"]
        for name, alias in names.items():
            self.assertEqual(bl._alias(name), alias, name)


class Conformance(unittest.TestCase):
    def test_the_shared_cases(self):
        document = json.loads(CASES.read_text(encoding="utf-8"))
        failures, steps = [], 0
        for case in document["cases"]:
            with bl.Session() as session:
                for index, step in enumerate(case["steps"]):
                    if step.get("wire_only") or step.get("handles"):
                        continue
                    steps += 1
                    expect = step["expect"]
                    printed = io.StringIO()
                    ok, value, kind, message = True, None, None, ""
                    with contextlib.redirect_stdout(printed):
                        try:
                            if "eval" in step:
                                value = session.eval(step["eval"])
                            elif "call" in step:
                                value = session.call(step["call"], *from_wire(step["args"]))
                            elif "set" in step:
                                value = session.set(step["set"], from_wire(step["value"]))
                            else:
                                value = session.get(step["get"])
                        except bl.BioLangError as error:
                            ok, kind, message = False, error.kind, error.message
                    wrong = []
                    if ok != expect["ok"]:
                        wrong.append("ok")
                    if "value" in expect and not same(to_wire(value), expect["value"]):
                        wrong.append("value")
                    if "output" in expect and printed.getvalue() != expect["output"]:
                        wrong.append("output")
                    if "error_kind" in expect and kind != expect["error_kind"]:
                        wrong.append("error_kind")
                    if "error_contains" in expect and expect["error_contains"] not in message:
                        wrong.append("error_contains")
                    if wrong:
                        failures.append(
                            f"{case['name']}, step {index}: {wrong} wrong "
                            f"(value={to_wire(value)!r}, output={printed.getvalue()!r}, error={kind}: {message})")
                    # A bundled package's function, called by its private
                    # name (__bl_apis.ncbi_gene), again through its function
                    # in the package's module (bl.apis.ncbi_gene), which runs
                    # in the shared session and imports the package itself.
                    function = package_function(step.get("call", ""))
                    if function is not None:
                        steps += 1
                        ok, value, kind, message = True, None, None, ""
                        try:
                            value = function(*from_wire(step["args"]))
                        except bl.BioLangError as error:
                            ok, kind, message = False, error.kind, error.message
                        wrong = [field for field, bad in (
                            ("ok", ok != expect["ok"]),
                            ("value", "value" in expect and not same(to_wire(value), expect["value"])),
                            ("error_kind", "error_kind" in expect and kind != expect["error_kind"]),
                            ("error_contains", "error_contains" in expect and expect["error_contains"] not in message),
                        ) if bad]
                        if wrong:
                            failures.append(
                                f"{case['name']}, step {index}, through {function.__module__}.{function.__name__}: "
                                f"{wrong} wrong (value={to_wire(value)!r}, error={kind}: {message})")
        self.assertEqual(failures, [], "\n".join(failures))
        self.assertGreater(steps, 20)


if __name__ == "__main__":
    unittest.main()
