#!/usr/bin/env node
// Writes native.json: the engine libraries a release carries for this
// package, with their SHA-256, which android/build.gradle and
// BioLangReactNative.podspec download and check. Run it after the release's
// files are attached, before `npm publish`:
//
//   node scripts/write-native-json.mjs                  # the release of package.json's version
//   node scripts/write-native-json.mjs --checksums path/to/sdk-checksums.sha256 [--base-url URL] [--partial]
//
// The checksums come from the release's sdk-checksums.sha256, which lists
// the files .github/workflows/sdk-builds.yml attaches. The licences of what
// is compiled into them, THIRD_PARTY_LICENSES.txt, come from the same place.

import { readFileSync, writeFileSync } from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { takeLicences } from '../../../scripts/release-licences.mjs';

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');

/** Rust target triple -> the file the release attaches. */
export const ANDROID = {
  'aarch64-linux-android': 'libbiolang-aarch64-linux-android.so',
  'armv7-linux-androideabi': 'libbiolang-armv7-linux-androideabi.so',
  'x86_64-linux-android': 'libbiolang-x86_64-linux-android.so',
};
export const IOS = 'BioLang.xcframework.zip';

const COMMENT =
  'The engine libraries this package\'s release carries, with their SHA-256: android/build.gradle and ' +
  'BioLangReactNative.podspec download them and refuse a file that does not match. Written before ' +
  'publishing by scripts/write-native-json.mjs from the release\'s sdk-checksums.sha256.';

/** native.json for a release, from the text of its sdk-checksums.sha256. */
export function nativeJsonFrom(checksumsText, baseUrl, partial = false) {
  const sums = new Map();
  for (const line of checksumsText.split(/\r?\n/)) {
    const match = line.match(/^([0-9a-fA-F]{64})\s+\*?(\S+)\s*$/);
    if (match) sums.set(match[2], match[1].toLowerCase());
  }
  const missing = [];
  const entry = (name) => {
    const sha256 = sums.get(name);
    if (!sha256) missing.push(name);
    return sha256 ? { name, sha256 } : null;
  };
  const android = {};
  for (const [target, name] of Object.entries(ANDROID)) {
    const found = entry(name);
    if (found) android[target] = found;
  }
  const ios = entry(IOS);
  if (missing.length && !partial) throw new Error(`not in the release's checksums: ${missing.join(', ')}`);
  return { comment: COMMENT, base_url: baseUrl, ios, android };
}

async function main(args) {
  const option = (name) => {
    const index = args.indexOf(name);
    return index === -1 ? null : args[index + 1];
  };
  const version = JSON.parse(readFileSync(path.join(root, 'package.json'), 'utf8')).version;
  let baseUrl = option('--base-url') ?? `https://github.com/oriclabs/biolang/releases/download/v${version}/`;
  if (!baseUrl.endsWith('/')) baseUrl += '/';
  const source = option('--checksums') ?? `${baseUrl}sdk-checksums.sha256`;
  let text;
  if (/^https?:/.test(source)) {
    const response = await fetch(source);
    if (!response.ok) throw new Error(`cannot fetch ${source}: HTTP ${response.status}`);
    text = await response.text();
  } else {
    text = readFileSync(source, 'utf8');
  }
  // --partial: a test release that carries only some of the files.
  const json = nativeJsonFrom(text, baseUrl, args.includes('--partial'));
  const licenses = await takeLicences(source, text, root);
  if (licenses) json.licenses = licenses;
  else if (!args.includes('--partial')) throw new Error("not in the release's checksums: THIRD_PARTY_LICENSES.txt");
  writeFileSync(path.join(root, 'native.json'), `${JSON.stringify(json, null, 2)}\n`);
  console.log(`wrote native.json for ${baseUrl}`);
}

if (process.argv[1] && path.resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  main(process.argv.slice(2)).catch((error) => {
    console.error(`write-native-json: ${error.message}`);
    process.exit(1);
  });
}
