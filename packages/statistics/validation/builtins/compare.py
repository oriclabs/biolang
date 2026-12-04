"""Compare BioLang's statistical builtins with R, value by value.

    python compare.py reference.txt biolang.txt

Both files hold lines of the form "@key value". Every key in the reference
must be present in the BioLang output and agree to one part in a million.
Exits 1 if any value is missing or differs.
"""
import math
import sys


def load(path):
    values = {}
    with open(path, encoding="utf-8", errors="replace") as handle:
        for line in handle:
            if line.startswith("@"):
                key, value = line[1:].split()[:2]
                try:
                    values[key] = float(value)
                except ValueError:
                    values[key] = math.nan
    return values


reference, actual = load(sys.argv[1]), load(sys.argv[2])
failures = []
for key, expected in reference.items():
    got = actual.get(key)
    if got is None:
        failures.append(f"{key}: missing from BioLang output (R {expected:.12g})")
    elif not (abs(got - expected) <= 1e-6 * max(abs(expected), 1e-12) or abs(got - expected) < 1e-10):
        failures.append(f"{key}: R {expected:.12g}, BioLang {got:.12g}")
print(f"{len(reference)} reference values; {len(reference) - len(failures)} agree to 1e-6")
for failure in failures:
    print("  " + failure)
sys.exit(1 if failures else 0)
