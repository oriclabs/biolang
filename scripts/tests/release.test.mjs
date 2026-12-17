// node --test scripts/tests/*.test.mjs
import assert from "node:assert/strict";
import { execFileSync, spawnSync } from "node:child_process";
import { createHash } from "node:crypto";
import { cpSync, existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import os from "node:os";
import path from "node:path";
import test from "node:test";
import { fileURLToPath } from "node:url";
import { attach } from "../attach-release-assets.mjs";
import { DECLARED, fixPins, versionProblems } from "../check-versions.mjs";
import { LICENCES } from "../dependency-licences.mjs";
import { LIBRARIES } from "../write-dart-prebuilt.mjs";

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..", "..");
const sha = (text) => createHash("sha256").update(text).digest("hex");
function folder(t, files = {}) {
  const dir = mkdtempSync(path.join(os.tmpdir(), "biolang-release-test-"));
  t.after(() => rmSync(dir, { recursive: true, force: true }));
  for (const [name, text] of Object.entries(files)) {
    mkdirSync(path.dirname(path.join(dir, name)), { recursive: true });
    writeFileSync(path.join(dir, name), text);
  }
  return dir;
}

// --- attach-release-assets.mjs, over a release held in memory ---------------

function release(assets, { digests = true } = {}) {
  const uploads = [];
  const gh = (args) => {
    if (args[1] === "view") {
      return JSON.stringify({
        assets: Object.entries(assets).map(([name, text]) =>
          text === null
            ? { name, state: "starter" }
            : { name, state: "uploaded", ...(digests && { digest: `sha256:${sha(text)}` }) }),
      });
    }
    if (args[1] === "download") {
      const name = args[args.indexOf("--pattern") + 1];
      writeFileSync(path.join(args[args.indexOf("--dir") + 1], name), assets[name]);
      return "";
    }
    assert.equal(args[1], "upload");
    uploads.push(path.basename(args[3]) + (args.includes("--clobber") ? " (replacing)" : ""));
    return "";
  };
  return { gh, uploads };
}
const log = () => {};

test("a first attach uploads everything, the checksum list last", (t) => {
  const dir = folder(t, { "sdk-checksums.sha256": "s", "b.so": "b", "z.so": "z" });
  const { gh, uploads } = release({ "bl.tar.gz": "bl" }); // release.yml's own file
  attach({ tag: "v1", dir, gh, log });
  assert.deepEqual(uploads, ["b.so", "z.so", "sdk-checksums.sha256"]);
});

test("a rerun with the same files uploads only what is missing or unfinished", (t) => {
  const dir = folder(t, { "a.so": "a", "b.so": "b", "c.so": "c" });
  const { gh, uploads } = release({ "a.so": "a", "b.so": null });
  attach({ tag: "v1", dir, gh, log });
  assert.deepEqual(uploads, ["b.so (replacing)", "c.so"]);
});

for (const digests of [true, false]) {
  test(`a file that differs stops everything (${digests ? "GitHub's digest" : "downloaded"})`, (t) => {
    const dir = folder(t, { "a.so": "rebuilt", "new.so": "n" });
    const { gh, uploads } = release({ "a.so": "a" }, { digests });
    assert.throws(() => attach({ tag: "v1", dir, gh, log }), /a\.so.*Re-run failed jobs/s);
    assert.deepEqual(uploads, []);
  });
}

// --- check-versions.mjs ------------------------------------------------------

function checkout(t) {
  const dir = folder(t);
  for (const file of ["Cargo.toml", "CHANGELOG.md", ...DECLARED.map(([file]) => file)]) {
    cpSync(path.join(root, file), path.join(dir, file), { recursive: true });
  }
  return dir;
}
const edit = (dir, file, change) =>
  writeFileSync(path.join(dir, file), change(readFileSync(path.join(dir, file), "utf8")));

test("this checkout's packages agree", () => {
  assert.deepEqual(versionProblems(), []);
});

test("a tag must be the version, with a dated changelog section", (t) => {
  const dir = checkout(t);
  const version = JSON.parse(readFileSync(path.join(dir, "npm/package.json"), "utf8")).version;
  const heading = (date) =>
    edit(dir, "CHANGELOG.md", (s) => s.replace(/^## \[.*$/m, `## [${version}] - ${date}`));
  heading("2026-12-31");
  assert.deepEqual(versionProblems({ root: dir, tag: `v${version}` }), []);
  for (const tag of ["v0.0.1", version, `v${version}-rc.1`, ""]) {
    assert.equal(versionProblems({ root: dir, tag }).length, 1, tag);
  }
  heading("RELEASE DATE");
  assert.match(versionProblems({ root: dir, tag: `v${version}` })[0].what, /no date/);
  assert.deepEqual(versionProblems({ root: dir }), []); // fine until there is a tag
});

test("each package that falls behind is named", (t) => {
  for (const [file] of DECLARED) {
    const dir = checkout(t);
    const version = JSON.parse(readFileSync(path.join(root, "npm/package.json"), "utf8")).version;
    edit(dir, file, (s) => s.replaceAll(version, "0.0.1"));
    assert.deepEqual(versionProblems({ root: dir }).map((p) => p.file), [file]);
  }
});

test("an engine crate pinned at another version is named", (t) => {
  const dir = checkout(t);
  edit(dir, "Cargo.toml", (s) => s.replace(/(bl-jit = \{[^}\n]*version = ")=[^"]+/, "$1=0.0.1"));
  const problems = versionProblems({ root: dir });
  assert.equal(problems.length, 1);
  assert.match(problems[0].what, /pins bl-jit at =0\.0\.1/);
});

test("--fix-pins moves every engine pin to a bumped workspace version, and nothing else", (t) => {
  const dir = checkout(t);
  edit(dir, "Cargo.toml", (s) => s.replace(/(\[workspace\.package\][^[]*?\nversion = ")[^"]+/, "$19.9.9"));
  const before = readFileSync(path.join(dir, "Cargo.toml"), "utf8");
  assert.equal(versionProblems({ root: dir }).filter((p) => /pins/.test(p.what)).length, 12);
  assert.equal(fixPins({ root: dir }).length, 12);
  const after = readFileSync(path.join(dir, "Cargo.toml"), "utf8");
  assert.equal(versionProblems({ root: dir }).filter((p) => /pins/.test(p.what)).length, 0);
  assert.equal((after.match(/version = "=9\.9\.9"/g) ?? []).length, 12);
  // Only the pins changed: the same lines, the same count of each.
  assert.equal(after.split("\n").length, before.split("\n").length);
  assert.equal(after.replaceAll("=9.9.9", "=X"), before.replace(/="=[^"]+"/g, '"=X"').replace(/"=[\d.]+"/g, '"=X"'));
  assert.deepEqual(fixPins({ root: dir }), []); // a second run changes nothing
});

// --- write-dart-prebuilt.mjs -------------------------------------------------

test("the Dart list is written whole or not at all, and --check guards publishing", (t) => {
  const names = [...Object.values(LIBRARIES), LICENCES];
  const sums = (list) => list.map((name) => `${sha(name)}  ${name}`).join("\n");
  const dir = folder(t, {
    all: sums(names),
    short: sums(names.slice(1)),
    unlicensed: sums(names.slice(0, -1)),
    [LICENCES]: LICENCES, // the release's file, beside its checksum lists
    "dart/hook/build.dart": "",
  });
  const out = path.join(dir, "dart", "hook", "prebuilt.json");
  const shipped = path.join(dir, "dart", LICENCES);
  const run = (...args) =>
    spawnSync(process.execPath, [path.join(root, "scripts/write-dart-prebuilt.mjs"), "--out", out, ...args], { encoding: "utf8" });

  const short = run("--checksums", path.join(dir, "short"));
  assert.equal(short.status, 1);
  assert.match(short.stderr, new RegExp(names[0]));
  assert.equal(existsSync(out), false);
  assert.match(run("--checksums", path.join(dir, "unlicensed")).stderr, /no THIRD_PARTY_LICENSES/);
  assert.equal(existsSync(out), false);

  assert.equal(run("--partial", "--checksums", path.join(dir, "short")).status, 0);
  assert.equal(run("--check").status, 1);
  assert.equal(run("--checksums", path.join(dir, "all")).status, 0);
  assert.equal(run("--check").status, 0);
  // The licences in the package must be there, and that release's.
  writeFileSync(shipped, "another release's");
  assert.match(run("--check").stderr, /is not the release's/);
  rmSync(shipped);
  assert.match(run("--check").stderr, /no THIRD_PARTY_LICENSES/);
  // A list written for a mirror, or for another version, is not for pub.dev.
  assert.equal(run("--checksums", path.join(dir, "all"), "--base-url", "file:///tmp/").status, 0);
  assert.equal(run("--check").status, 1);
});

test("a checkout's own empty Dart list is refused", () => {
  assert.throws(() => execFileSync(process.execPath, [path.join(root, "scripts/write-dart-prebuilt.mjs"), "--check"], { stdio: "pipe" }));
});
