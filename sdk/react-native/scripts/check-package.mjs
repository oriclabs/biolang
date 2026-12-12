#!/usr/bin/env node
// Before packing: cpp/biolang.h is the C interface's header (in a checkout),
// and, with --release (before publishing), native.json lists the release's
// libraries, so an app can get them without building the engine, and the
// package has the licences of what is compiled into them.

import { existsSync, readFileSync } from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { licenceProblems } from '../../../scripts/release-licences.mjs';

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
const problems = [];

const header = path.join(root, '..', '..', 'crates', 'bl-ffi', 'include', 'biolang.h');
if (existsSync(header)) {
  const normal = (file) => readFileSync(file, 'utf8').replace(/\r\n/g, '\n');
  if (normal(header) !== normal(path.join(root, 'cpp', 'biolang.h'))) {
    problems.push('cpp/biolang.h differs from crates/bl-ffi/include/biolang.h: copy it over');
  }
}

const version = JSON.parse(readFileSync(path.join(root, 'package.json'), 'utf8')).version;
const native = JSON.parse(readFileSync(path.join(root, 'native.json'), 'utf8'));
if (process.argv.includes('--release')) {
  problems.push(...licenceProblems(root, native.licenses));
  if (!native.ios || Object.keys(native.android ?? {}).length !== 3) {
    problems.push('native.json does not list the release\'s libraries: run node scripts/write-native-json.mjs');
  }
  if (!String(native.base_url).includes(`/v${version}/`)) {
    problems.push(`native.json's base_url is not the v${version} release`);
  }
}

if (problems.length) {
  for (const problem of problems) console.error(`check-package: ${problem}`);
  process.exit(1);
}
