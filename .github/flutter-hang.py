"""Runs the test by turns, and says where the app is when nothing is heard."""
import json, os, signal, subprocess, sys, threading, time

AFTER_BUILD = 300  # seconds for the tests, which take less than one minute
TOTAL = 100 * 60
start = time.time()
os.makedirs("logs", exist_ok=True)


def out(*command, limit=120):
    try:
        done = subprocess.run(command, capture_output=True, text=True, timeout=limit, errors="replace")
        return done.stdout + done.stderr
    except subprocess.TimeoutExpired:
        return f"(no answer in {limit} s)"


devices = json.loads(out("xcrun", "simctl", "list", "devices", "available", "-j").split("\nwarning")[0])["devices"]
phone = next(d["udid"] for os_, all_ in devices.items() if "iOS" in os_ for d in all_ if d["name"].startswith("iPhone"))


def one(number, side):
    out("xcrun", "simctl", "shutdown", phone)
    out("xcrun", "simctl", "erase", phone)
    out("xcrun", "simctl", "boot", phone, limit=300)
    out("xcrun", "simctl", "bootstatus", phone, "-b", limit=600)
    began, lines, marks = time.time(), [], {}
    run = subprocess.Popen(
        ["flutter", "test", "integration_test", "--verbose", "--reporter", "expanded", "-d", phone],
        cwd=f"{side}/sdk/dart/flutter_example", start_new_session=True, text=True, errors="replace",
        stdout=subprocess.PIPE, stderr=subprocess.STDOUT)

    def read():
        for line in run.stdout:
            at = time.time() - began
            lines.append(f"{at:7.1f} {line}")
            for mark in ("Xcode build done", "VM Service", "+0: the bundled library", "All tests passed"):
                if mark in line:
                    marks.setdefault(mark, round(at))

    reader = threading.Thread(target=read, daemon=True)
    reader.start()
    result = "hang"
    while True:
        if run.poll() is not None:
            result = "pass" if run.returncode == 0 else f"exit {run.returncode}"
            break
        now = time.time() - began
        if now > 900 or now > marks.get("Xcode build done", 1e9) + AFTER_BUILD:
            break
        time.sleep(1)
    name = f"logs/{number:02d}-{side}-{result.replace(' ', '')}"
    if result == "hang":
        pids = out("pgrep", "-x", "Runner").split()
        print("app processes:", pids, flush=True)
        for pid in pids:
            stacks = out("sudo", "sample", pid, "5", "-mayDie")
            open(f"{name}-stacks-{pid}.txt", "w").write(stacks)
        open(f"{name}-ps.txt", "w").write(out("ps", "-axo", "pid,ppid,%cpu,etime,command"))
        open(f"{name}-app.log", "w").write(out(
            "xcrun", "simctl", "spawn", phone, "log", "show", "--last", "8m", "--style", "compact",
            "--predicate", 'process == "Runner"', limit=300))
        os.killpg(run.pid, signal.SIGKILL)
    reader.join(10)
    open(f"{name}.log", "w").write("".join(lines))
    print(f"RESULT {number} {side} {result} {marks} load {os.getloadavg()[0]:.1f}", flush=True)


number = int(sys.argv[1]) - 1
for turn in range(10):
    if time.time() - start > TOTAL - 900:
        break
    one(turn + 1, ("old", "new")[(number + turn) % 2])
