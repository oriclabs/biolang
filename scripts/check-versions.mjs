#!/usr/bin/env node
// Every package carries the engine's version, and a release tag must be that
// version. Used by ci.yml, at the start of release.yml and sdk-builds.yml,
// and by check-generated.mjs before a push:
//
//   node scripts/check-versions.mjs               # the packages agree
//   node scripts/check-versions.mjs --tag v1.9.0  # and the tag is their version
//
// With --tag, CHANGELOG.md must also have a dated section for the version, so
// a date left as a placeholder stops the release.
//
// Compared rather than rewritten: which version is right is a release
// decision. (npm sat at 1.1.0 through three releases when nothing checked.)
// Python takes its version from Cargo, Go from its tag, and the podspec from
// package.json.

import { readFileSync } from "node:fs";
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
  // The engine the bundled apis package is released with is its floor.
  ["packages/apis/biolang.toml", match(/^biolang\s*=\s*">=([^"]+)"/m)],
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
    // A release without a registry key could install nothing from the
    // registry: bl install would refuse every package.
    const keys = read("crates/bl-runtime/src/registry-keys.txt")
      .split(/\r?\n/)
      .filter((line) => /^[0-9a-f]{16}\s+\S{43}=$/.test(line.trim()));
    if (!keys.length) {
      problems.push({
        what: "crates/bl-runtime/src/registry-keys.txt has no registry signing key",
        file: "crates/bl-runtime/src/registry-keys.txt",
        fix: "run node scripts/registry/make-signing-key.mjs and commit the key it adds",
      });
    }
    // Nor without a release key: bl update would refuse the next release.
    const releaseKeys = read("crates/bl-cli/src/release-keys.txt")
      .split(/\r?\n/)
      .filter((line) => /^[0-9a-f]{16}\s+\S{43}=$/.test(line.trim()));
    if (!releaseKeys.length) {
      problems.push({
        what: "crates/bl-cli/src/release-keys.txt has no release signing key",
        file: "crates/bl-cli/src/release-keys.txt",
        fix: "run node scripts/registry/make-signing-key.mjs --release and commit the key it adds",
      });
    }
  }
  return problems;
}

if (process.argv[1] && path.resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  const at = process.argv.indexOf("--tag");
  const tag = at === -1 ? null : (process.argv[at + 1] ?? "");
  const problems = versionProblems({ tag });
  for (const { what, fix } of problems) {
    console.error(`${process.env.GITHUB_ACTIONS ? "::error::" : ""}${what}; ${fix}`);
  }
  if (problems.length) process.exit(1);
  console.log(tag === null ? "Every package has the workspace's version." : `Every package is ${tag.slice(1)}, as tagged.`);
}
