#!/usr/bin/env python3
"""Runs the Flutter example's integration test on a booted iOS simulator.

    python3 scripts/flutter-ios-test.py <simulator udid>

`flutter test integration_test` starts the app and only then begins to read
its log, where the app says once at which address its VM service listens. On a
slow Mac that line has gone by when the reading starts, and the command waits
for ever (8 of 8 runs on 14 December 2026, with 1.9.1 and 1.10 alike). Here the
log is read before the app starts, and the result is what the tests print.
"""
import plistlib
import re
import subprocess
import sys
import threading
import time
from pathlib import Path

EXAMPLE = Path(__file__).resolve().parent.parent / "sdk" / "dart" / "flutter_example"
APP = EXAMPLE / "build" / "ios" / "iphonesimulator" / "Runner.app"
LIMIT = 600  # seconds for the tests, which take less than a minute
PROCESS = 'processImagePath ENDSWITH "/Runner"'

phone = sys.argv[1]
lines = []
changed = threading.Condition()


def simctl(*command, check=True):
    return subprocess.run(["xcrun", "simctl", *command], check=check, text=True, capture_output=True, errors="replace")


def follow(command):
    """Starts a command and keeps what it prints."""
    run = subprocess.Popen(command, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True, errors="replace")

    def read():
        for line in run.stdout:
            with changed:
                lines.append(line.rstrip())
                changed.notify_all()

    threading.Thread(target=read, daemon=True).start()
    return run


def wait_for(pattern, seconds):
    """The first line that has the pattern, or None."""
    end = time.monotonic() + seconds
    looked = 0
    with changed:
        while True:
            for line in lines[looked:]:
                if re.search(pattern, line):
                    return line
            looked = len(lines)
            left = end - time.monotonic()
            if left <= 0 or not changed.wait(left):
                return None


subprocess.run(
    ["flutter", "build", "ios", "--simulator", "--debug", "-t", "integration_test/biolang_test.dart"],
    cwd=EXAMPLE, check=True)
bundle = plistlib.loads((APP / "Info.plist").read_bytes())["CFBundleIdentifier"]
simctl("uninstall", phone, bundle, check=False)
simctl("install", phone, str(APP))

log = follow(["xcrun", "simctl", "spawn", phone, "log", "stream", "--style", "compact", "--predicate", PROCESS])
if not wait_for("^Filtering the log data", 120):
    sys.exit("the simulator's log cannot be read")
time.sleep(2)
app = follow(["xcrun", "simctl", "launch", "--console-pty", "--terminate-running-process", phone, bundle])

ended = wait_for(r"All tests passed|Some tests failed", LIMIT)
if ended is None:
    # The stream leaves lines out when the system is busy; the stored log has them.
    stored = simctl("spawn", phone, "log", "show", "--last", "12m", "--style", "compact", "--predicate", PROCESS, check=False)
    # Only this run's: an earlier one may have written there too.
    own = next((m[1] for m in (re.match(re.escape(bundle) + r": (\d+)", line) for line in lines) if m), None)
    lines.extend(line for line in stored.stdout.splitlines() if own and f"Runner[{own}:" in line)
    ended = next((line for line in lines if re.search(r"All tests passed|Some tests failed", line)), None)
simctl("terminate", phone, bundle, check=False)
for run in (app, log):
    run.kill()

shown = set()
for line in lines:
    said = line.partition("flutter: ")[2]
    if said and said not in shown:
        shown.add(said)
        print(said)
if ended is None:
    print("\n".join(lines[-80:]))
    print(f"no result from the app in {LIMIT} seconds")
    sys.exit(124)
sys.exit(0 if "All tests passed" in ended else 1)
