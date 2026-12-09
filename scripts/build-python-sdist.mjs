#!/usr/bin/env node
// Builds the Python package's source distribution, for platforms with no
// wheel (pip then compiles it, with Rust):
//
//   node scripts/build-python-sdist.mjs [output directory]
//
// `maturin sdist` carries the Rust crates but not packages/, which bl-embed
// compiles in (crates/bl-embed/build.rs) and which lies outside every crate,
// where maturin refuses to reach. Without it a wheel built from the sdist
// would lack `import "statistics"` and the rest, with only a build warning.
// So this runs maturin, then adds packages/ (each package's biolang.toml and
// src/**/*.bl, tracked files only) at the sdist's top level, which is where
// crates/bl-embed/../../packages points inside it, and packs it again.
//
// Needs git, tar and maturin on PATH (or MATURIN naming it).

import { execFileSync } from 'node:child_process';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
const out = path.resolve(process.argv[2] ?? path.join(root, 'target', 'python-sdist'));
const stage = fs.mkdtempSync(path.join(os.tmpdir(), 'biolang-sdist-'));
process.on('exit', () => fs.rmSync(stage, { recursive: true, force: true }));

const run = (cmd, args, opts = {}) =>
  execFileSync(cmd, args, { stdio: ['ignore', 'pipe', 'inherit'], encoding: 'utf8', ...opts });

// 1. maturin's sdist, into the staging folder.
run(process.env.MATURIN ?? 'maturin', ['sdist', '--out', stage], { cwd: path.join(root, 'crates', 'bl-py') });
const built = fs.readdirSync(stage).find((f) => /^biolang-.*\.tar\.gz$/.test(f));
if (!built) throw new Error('maturin made no sdist');
const top = built.replace(/\.tar\.gz$/, '');

// 2. Unpack it. Relative names and cwd, so neither GNU tar nor bsdtar takes
// a Windows drive letter for a remote host.
run('tar', ['-xzf', built], { cwd: stage });
const tree = path.join(stage, top);
if (fs.existsSync(path.join(tree, 'packages'))) throw new Error('the sdist already has packages/');

// 3. The package sources bl-embed compiles in.
const files = run('git', ['ls-files', '-z', '--', 'packages'], { cwd: root })
  .split('\0')
  .filter((f) => /^packages\/[^/]+\/(biolang\.toml|src\/.*\.bl)$/.test(f));
for (const file of files) {
  const dest = path.join(tree, file);
  fs.mkdirSync(path.dirname(dest), { recursive: true });
  fs.copyFileSync(path.join(root, file), dest);
}
const others = run('git', ['ls-files', '-z', '--others', '--exclude-standard', '--', 'packages'], { cwd: root })
  .split('\0')
  .filter((f) => /^packages\/[^/]+\/(biolang\.toml|src\/.*\.bl)$/.test(f));
for (const file of others) console.warn(`warning: ${file} is not tracked by git, so it is left out`);

// 4. Pack it again, under the same name.
fs.rmSync(path.join(stage, built));
run('tar', ['-czf', built, top], { cwd: stage });
fs.mkdirSync(out, { recursive: true });
fs.copyFileSync(path.join(stage, built), path.join(out, built));
console.log(`${path.join(out, built)}: ${files.length} package files added`);
