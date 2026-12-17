#!/usr/bin/env node
// Every package carries the engine's version, and a release tag must be that
// version. Used by ci.yml, at the start of release.yml and sdk-builds.yml,
// and by check-generated.mjs before a push:
//
//   node scripts/check-versions.mjs               # the packages agree
//   node scripts/check-versions.mjs --tag v1.9.0  # and the tag is their version
//   node scripts/check-versions.mjs --fix-pins    # set the engine crates' pins
//
// With --tag, CHANGELOG.md must also have a dated section for the version, so
// a date left as a placeholder stops the release.
//
// Compared rather than rewritten: which version is right is a release
// decision. The one exception is the engine crates' exact pins in
// [workspace.dependencies] (`version = "=1.9.1"` beside each path): they are
// not a decision but a copy of the workspace version, so --fix-pins writes
// it into them. Bump [workspace.package] version, then run it. (npm sat at 1.1.0 through three releases when nothing checked.)
// Python and Rust (sdk/rust) take their version from Cargo, Go from its tag,
// and the podspec from package.json.

import { readFileSync, writeFileSync } from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const repository = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");

const json = (pick) => (text) => pick(JSON.parse(text));
const match = (pattern) => (text) => text.match(pattern)?.[1];
const WORKSPACE = "Cargo.toml";
const readWorkspace = (text) =>
  text.split(/\[workspace\.package\]/)[1]?.match(/^\s*version\s*=\s*"([^"]+)"/m)?.[1];

/** [file, how to read the version it declares]. */
export const DECLARED = [
  ["npm/package.json", json((m) => m.version)],
  ["npm/version.js", match(/export const version\s*=\s*"([^"]+)"/)],
  ["sdk/react-native/package.json", json((m) => m.version)],
  ["sdk/react-native/package-lock.json", json((m) => m.packages?.[""]?.version)],
  ["sdk/react-native/native.json", json((m) => m.base_url?.match(/\/v([^/]+)\/$/)?.[1])],
  ["sdk/dart/pubspec.yaml", match(/^version:\s*(\S+)/m)],
  ["sdk/dart/CHANGELOG.md", match(/^## (\S+)/m)],
  ["sdk/dart/hook/prebuilt.json", json((m) => m.base_url?.match(/\/v([^/]+)\/$/)?.[1])],
  ["sdk/dotnet/BioLang/BioLang.csproj", match(/<Version>([^<]+)<\/Version>/)],
  ["sdk/dotnet/samples/MobileCheck/Android/MobileCheck.Android.csproj", match(/<BioLangVersion[^>]*>([^<]+)</)],
  ["sdk/dotnet/samples/MobileCheck/iOS/MobileCheck.iOS.csproj", match(/<BioLangVersion[^>]*>([^<]+)</)],
  ["crates/bl-r/DESCRIPTION", match(/^Version:\s*(\S+)/m)],
  ["crates/bl-r/src/rust/Cargo.toml", match(/^version\s*=\s*"([^"]+)"/m)],
];

const PIN = /^([\w-]+\s*=\s*\{[^}\n]*\bpath\s*=[^}\n]*\bversion\s*=\s*")([^"]+)(")/gm;

/**
 * Sets every exact pin in [workspace.dependencies] to the workspace version;
 * returns the names of the dependencies it changed.
 */
export function fixPins({ root = repository } = {}) {
  const file = path.join(root, WORKSPACE);
  const text = readFileSync(file, "utf8");
  const version = readWorkspace(text);
  if (!version) throw new Error("Cargo.toml declares no workspace version");
  const [before, rest = ""] = text.split(/(?<=\[workspace\.dependencies\])/);
  const end = rest.search(/^\[/m);
  const [body, after] = end < 0 ? [rest, ""] : [rest.slice(0, end), rest.slice(end)];
  const changed = [];
  const fixed = body.replace(PIN, (line, head, pinned, tail) => {
    if (pinned === `=${version}`) return line;
    changed.push(head.match(/^[\w-]+/)[0]);
    return `${head}=${version}${tail}`;
  });
  if (changed.length) writeFileSync(file, before + fixed + after);
  return changed;
}

/** What is wrong, as [{what, file, fix}]; empty when all is well. */
export function versionProblems({ tag = null, root = repository } = {}) {
  const read = (file) => readFileSync(path.join(root, file), "utf8");
  const version = readWorkspace(read(WORKSPACE));
  if (!version) {
    return [{
      what: "Cargo.toml declares no workspace version",
      file: WORKSPACE,
      fix: "check that [workspace.package] still has a version",
    }];
  }
  const problems = [];
  // The engine crates published for the `biolang` crate are pinned to each
  // other's exact version in [workspace.dependencies]: crates.io needs a
  // version beside each path, and a pin left behind would build the new
  // `biolang` against the old engine.
  const dependencies = read(WORKSPACE).split(/\[workspace\.dependencies\]/)[1]?.split(/^\[/m)[0] ?? "";
  for (const [, name, pinned] of dependencies.matchAll(/^([\w-]+)\s*=\s*\{[^}\n]*\bpath\s*=[^}\n]*\bversion\s*=\s*"([^"]+)"/gm)) {
    if (pinned !== `=${version}`) {
      problems.push({
        what: `Cargo.toml pins ${name} at ${pinned}, the workspace is ${version}`,
        file: WORKSPACE,
        fix: `set its version to "=${version}" in [workspace.dependencies]`,
      });
    }
  }
  for (const [file, pick] of DECLARED) {
    const found = pick(read(file));
    if (found !== version) {
      problems.push({
        what: `${file} says ${found ?? "no version"}, the workspace ${version}`,
        file,
        fix: `set it to ${version}, or correct Cargo.toml`,
      });
    }
  }
  if (tag !== null) {
    if (tag !== `v${version}`) {
      problems.push({
        what: `the tag is ${tag || "empty"}, the packages are ${version}`,
        file: WORKSPACE,
        fix: `tag v${version}, or set the version in every package first`,
      });
    }
    const heading = read("CHANGELOG.md").split(/\r?\n/).find((line) => line.startsWith(`## [${version}]`));
    if (!/ - \d{4}-\d{2}-\d{2}$/.test(heading ?? "")) {
      problems.push({
        what: heading
          ? `CHANGELOG.md has no date for ${version} yet: "${heading}"`
          : `CHANGELOG.md has no section for ${version}`,
        file: "CHANGELOG.md",
        fix: `head the section "## [${version}] - YYYY-MM-DD", with the release date`,
      });
    }
  }
  return problems;
}

if (process.argv[1] && path.resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  if (process.argv.includes("--fix-pins")) {
    const changed = fixPins();
    console.log(changed.length ? `Pinned ${changed.join(", ")} to the workspace version.` : "Every pin is the workspace version.");
    process.exit(0);
  }
  const at = process.argv.indexOf("--tag");
  const tag = at === -1 ? null : (process.argv[at + 1] ?? "");
  const problems = versionProblems({ tag });
  for (const { what, fix } of problems) {
    console.error(`${process.env.GITHUB_ACTIONS ? "::error::" : ""}${what}; ${fix}`);
  }
  if (problems.length) process.exit(1);
  console.log(tag === null ? "Every package has the workspace's version." : `Every package is ${tag.slice(1)}, as tagged.`);
}
