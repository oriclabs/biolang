#!/usr/bin/env node
// Writes sdk/dart/hook/prebuilt.json: the C library for each platform that a
// release carries, with its SHA-256, for the Dart package's build hook to
// download when the package is installed on its own (from pub.dev).
//
// Run it after the release's files are attached, before `dart pub publish`:
//
//   node scripts/write-dart-prebuilt.mjs                 # the release of sdk/dart's version
//   node scripts/write-dart-prebuilt.mjs --checksums out/sdk-checksums.sha256
//   node scripts/write-dart-prebuilt.mjs --base-url file:///C:/mirror/ --checksums ...
//   node scripts/write-dart-prebuilt.mjs --check         # is the list there complete?
//
// It writes nothing and fails when a library is missing (--partial allows
// that, for a test release with only some). pub.dev has no hook to run before
// publishing, so publish with the check in front:
//
//   node scripts/write-dart-prebuilt.mjs --check && (cd sdk/dart && dart pub publish)
//
// The checksums come from the release's sdk-checksums.sha256, which lists the
// bare libraries .github/workflows/sdk-builds.yml attaches (LIBRARIES below).
// The licences of what is compiled into them, THIRD_PARTY_LICENSES.txt, come
// from the same place and go into the package.

import { readFileSync, writeFileSync } from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { licenceProblems, takeLicences } from "./release-licences.mjs";

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");

/** Rust target triple (the hook's key) -> the file the release attaches. */
export const LIBRARIES = {
  "x86_64-unknown-linux-gnu": "libbiolang-x86_64-unknown-linux-gnu.so",
  "aarch64-unknown-linux-gnu": "libbiolang-aarch64-unknown-linux-gnu.so",
  "x86_64-apple-darwin": "libbiolang-x86_64-apple-darwin.dylib",
  "aarch64-apple-darwin": "libbiolang-aarch64-apple-darwin.dylib",
  "x86_64-pc-windows-msvc": "biolang-x86_64-pc-windows-msvc.dll",
  "aarch64-linux-android": "libbiolang-aarch64-linux-android.so",
  "armv7-linux-androideabi": "libbiolang-armv7-linux-androideabi.so",
  "x86_64-linux-android": "libbiolang-x86_64-linux-android.so",
  // iOS: dynamic libraries, which Flutter wraps in a framework (Dart native
  // assets cannot link a static library yet).
  "aarch64-apple-ios": "libbiolang-aarch64-apple-ios.dylib",
  "aarch64-apple-ios-sim": "libbiolang-aarch64-apple-ios-sim.dylib",
  "x86_64-apple-ios": "libbiolang-x86_64-apple-ios.dylib",
};

const COMMENT =
  "Prebuilt libraries for when this package is not inside the BioLang source tree (from pub.dev). " +
  "Written before publishing by scripts/write-dart-prebuilt.mjs from the release's sdk-checksums.sha256. " +
  "See lib/src/hook/prebuilt.dart.";

/** What is wrong with a manifest about to be published as `version`. */
export function manifestProblems(manifest, version) {
  const problems = [];
  const releases = `https://github.com/oriclabs/biolang/releases/download/v${version}/`;
  if (manifest.base_url !== releases) problems.push(`base_url is ${manifest.base_url}, not ${releases}`);
  for (const [target, name] of Object.entries(LIBRARIES)) {
    const entry = manifest.files?.[target];
    if (!entry) problems.push(`no library for ${target}`);
    else if (entry.name !== name || !/^[0-9a-f]{64}$/.test(entry.sha256 ?? "")) problems.push(`a bad entry for ${target}`);
  }
  return problems;
}

/** The manifest for a release, from the text of its sdk-checksums.sha256. */
export function manifestFrom(checksumsText, baseUrl) {
  const sums = new Map();
  for (const line of checksumsText.split(/\r?\n/)) {
    const match = line.match(/^([0-9a-fA-F]{64})\s+\*?(\S+)\s*$/);
    if (match) sums.set(match[2], match[1].toLowerCase());
  }
  const files = {};
  const missing = [];
  for (const [target, name] of Object.entries(LIBRARIES)) {
    const sha256 = sums.get(name);
    if (sha256) files[target] = { name, sha256 };
    else missing.push(name);
  }
  if (Object.keys(files).length === 0) {
    throw new Error("the checksums list none of the Dart package's libraries; is this a release from before they were attached?");
  }
  return { manifest: { comment: COMMENT, base_url: baseUrl, files }, missing };
}

function pubspecVersion() {
  const pubspec = readFileSync(path.join(root, "sdk", "dart", "pubspec.yaml"), "utf8");
  const version = pubspec.match(/^version:\s*(\S+)/m)?.[1];
  if (!version) throw new Error("sdk/dart/pubspec.yaml has no version");
  return version;
}

async function main(args) {
  const option = (name) => {
    const index = args.indexOf(name);
    return index === -1 ? null : args[index + 1];
  };
  const version = option("--version") ?? pubspecVersion();
  const baseUrl = option("--base-url") ?? `https://github.com/oriclabs/biolang/releases/download/v${version}/`;
  const source = option("--checksums") ?? `${baseUrl}sdk-checksums.sha256`;
  const out = option("--out") ?? path.join(root, "sdk", "dart", "hook", "prebuilt.json");
  const dartPackage = path.resolve(path.dirname(out), "..");

  if (args.includes("--check")) {
    const listed = JSON.parse(readFileSync(out, "utf8"));
    const problems = [...manifestProblems(listed, version), ...licenceProblems(dartPackage, listed.licenses)];
    if (problems.length) {
      throw new Error(`do not publish, ${path.relative(process.cwd(), out)} has ${problems.join("; ")}. ` +
        "Run this without --check once the release has its files.");
    }
    console.log(`${path.relative(process.cwd(), out)} lists every library of v${version}`);
    return;
  }

  let text;
  if (/^https?:/.test(source)) {
    const response = await fetch(source);
    if (!response.ok) throw new Error(`cannot fetch ${source}: HTTP ${response.status}`);
    text = await response.text();
  } else {
    text = readFileSync(source, "utf8");
  }
  const { manifest, missing } = manifestFrom(text, baseUrl.endsWith("/") ? baseUrl : `${baseUrl}/`);
  if (missing.length && !args.includes("--partial")) {
    throw new Error(`not in the release: ${missing.join(", ")}; nothing was written`);
  }
  const licenses = await takeLicences(source, text, dartPackage);
  if (licenses) manifest.licenses = licenses;
  else if (args.includes("--partial")) console.warn("the release has no THIRD_PARTY_LICENSES.txt");
  else throw new Error("the release has no THIRD_PARTY_LICENSES.txt; nothing was written");
  writeFileSync(out, `${JSON.stringify(manifest, null, 2)}\n`);
  console.log(`wrote ${path.relative(process.cwd(), out)}: ${Object.keys(manifest.files).length} libraries for ${manifest.base_url}`);
  if (missing.length) console.warn(`not in the release: ${missing.join(", ")}`);
}

if (process.argv[1] && path.resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  main(process.argv.slice(2)).catch((error) => {
    console.error(`write-dart-prebuilt: ${error.message}`);
    process.exit(1);
  });
}
