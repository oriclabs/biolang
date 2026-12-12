#!/usr/bin/env node
// Builds a self-contained source package of the biolang R package:
//
//   node scripts/build-r-package.mjs [output directory]
//
// In this repository the package's Rust half reaches the engine's crates by
// path (crates/bl-r/src/rust/Cargo.toml), which a source tarball cannot
// carry. This copies the package to a staging folder, copies in every
// engine crate it needs (optional ones too, since Cargo resolves them),
// turns their workspace-inherited settings into plain ones, vendors every
// crates.io dependency with `cargo vendor` into src/rust/vendor.tar.xz, and
// runs `R CMD build`. The
// result installs with R CMD INSTALL and Rust, without network access.
//
// Needs git, cargo and R on PATH (on Windows, R's bin folder).

import { execFileSync } from 'node:child_process';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { LICENCES, write as writeLicences } from './dependency-licences.mjs';

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
const out = path.resolve(process.argv[2] ?? path.join(root, 'target', 'r-package'));
const stage = fs.mkdtempSync(path.join(os.tmpdir(), 'biolang-r-'));
const pkg = path.join(stage, 'biolang');
const rust = path.join(pkg, 'src', 'rust');
process.on('exit', () => fs.rmSync(stage, { recursive: true, force: true }));

const run = (cmd, args, opts = {}) =>
  execFileSync(cmd, args, { stdio: ['ignore', 'pipe', 'inherit'], encoding: 'utf8', ...opts });
const tracked = (dir) =>
  run('git', ['ls-files', '-z', '--', dir], { cwd: root }).split('\0').filter(Boolean);

// Only tracked files are copied, so a new file that is not yet added to git
// (a build.rs, say) would be left out without a word, and the package would
// fail to build. Name any such files.
function warnUntracked(fromDir, skip) {
  const others = run('git', ['ls-files', '-z', '--others', '--exclude-standard', '--', fromDir], { cwd: root })
    .split('\0')
    .filter(Boolean)
    .filter((file) => !skip(path.relative(fromDir, file).split(path.sep).join('/')));
  for (const file of others) console.warn(`warning: ${file} is not tracked by git, so it is left out`);
}

function copyTracked(fromDir, toDir, skip = () => false) {
  warnUntracked(fromDir, skip);
  for (const file of tracked(fromDir)) {
    const rel = path.relative(fromDir, file).split(path.sep).join('/');
    if (skip(rel)) continue;
    const dest = path.join(toDir, rel);
    fs.mkdirSync(path.dirname(dest), { recursive: true });
    fs.copyFileSync(path.join(root, file), dest);
  }
}

// --- The workspace's shared settings -------------------------------------

const rootToml = fs.readFileSync(path.join(root, 'Cargo.toml'), 'utf8').replace(/\r\n/g, '\n');
function section(text, name) {
  const start = text.indexOf(`\n[${name}]\n`);
  if (start < 0) return [];
  const body = text.slice(start + name.length + 4);
  const end = body.search(/^\[/m);
  return (end < 0 ? body : body.slice(0, end)).split('\n');
}
const workspacePackage = new Map();
for (const line of section(rootToml, 'workspace.package')) {
  const m = line.match(/^([\w-]+)\s*=\s*(.+)$/);
  if (m) workspacePackage.set(m[1], m[2]);
}
const workspaceDeps = new Map();
for (const line of section(rootToml, 'workspace.dependencies')) {
  const m = line.match(/^([\w-]+)\s*=\s*(.+)$/);
  if (m) workspaceDeps.set(m[1], m[2].trim());
}

// --- Which engine crates the package needs --------------------------------

const crateDirOf = (name) => {
  const spec = workspaceDeps.get(name);
  const m = spec?.match(/path\s*=\s*"crates\/([^"]+)"/);
  return m ? m[1] : null;
};

function localDeps(manifest) {
  // Every dependency that is a local crate, in [dependencies],
  // [build-dependencies] and target-specific tables, optional or not.
  const deps = new Set();
  let inDeps = false;
  for (const line of manifest.split('\n')) {
    const header = line.match(/^\[(.+)\]\s*$/);
    if (header) {
      inDeps = /(^|\.)(dependencies|build-dependencies)$/.test(header[1]) && !/dev-dependencies/.test(header[1]);
      continue;
    }
    if (!inDeps) continue;
    const m = line.match(/^([\w-]+)(\.workspace\s*=\s*true|\s*=\s*\{[^}]*\b(workspace\s*=\s*true|path\s*=\s*"\.\.\/([^"]+)")[^}]*\})/);
    if (!m) continue;
    const dir = m[4] ?? crateDirOf(m[1]);
    if (dir) deps.add(dir);
  }
  return deps;
}

const readManifest = (dir) =>
  fs.readFileSync(path.join(root, 'crates', dir, 'Cargo.toml'), 'utf8').replace(/\r\n/g, '\n');

const needed = new Set();
const queue = ['bl-core', 'bl-embed'];
while (queue.length) {
  const dir = queue.shift();
  if (needed.has(dir)) continue;
  needed.add(dir);
  for (const dep of localDeps(readManifest(dir))) queue.push(dep);
}

// --- Standalone manifests --------------------------------------------------

function standalone(manifest) {
  const lines = [];
  let skipping = false;
  for (const line of manifest.split('\n')) {
    const header = line.match(/^\[\[?(.+?)\]\]?\s*$/);
    if (header) {
      // Tests, benches and examples are not copied.
      skipping = /dev-dependencies$/.test(header[1]) || /^\[\[(test|bench|example)\]\]/.test(line);
    }
    if (skipping) continue;
    // `version.workspace = true` and the like
    let m = line.match(/^([\w-]+)\.workspace\s*=\s*true\s*$/);
    if (m && workspacePackage.has(m[1])) {
      lines.push(`${m[1]} = ${workspacePackage.get(m[1])}`);
      continue;
    }
    // `dep = { workspace = true, optional = true }` and `dep.workspace = true`
    m = line.match(/^([\w-]+)(?:\.workspace\s*=\s*true|\s*=\s*\{(.*)\bworkspace\s*=\s*true\s*,?(.*)\})\s*$/);
    if (m) {
      const spec = workspaceDeps.get(m[1]);
      if (!spec) throw new Error(`no workspace dependency ${m[1]}`);
      const fields = inlineTable(spec.startsWith('{') ? spec.slice(1, -1) : `version = ${spec}`);
      // The crate's keys (optional, default-features) replace the
      // workspace's; features add to them.
      for (const [key, value] of inlineTable(`${m[2] ?? ''},${m[3] ?? ''}`)) {
        if (key === 'features' && fields.has('features')) {
          const all = [...fields.get('features').matchAll(/"[^"]*"/g), ...value.matchAll(/"[^"]*"/g)].map((f) => f[0]);
          fields.set('features', `[${[...new Set(all)].join(', ')}]`);
        } else {
          fields.set(key, value);
        }
      }
      if (fields.has('path')) {
        fields.set('path', fields.get('path').replace(/^"crates\//, '"../'));
      }
      lines.push(`${m[1]} = { ${[...fields].map(([k, v]) => `${k} = ${v}`).join(', ')} }`);
      continue;
    }
    lines.push(line);
  }
  return lines.join('\n');
}

// `key = value, key = [..]` (one line, as the manifests write them).
function inlineTable(text) {
  const fields = new Map();
  for (const m of text.matchAll(/([\w-]+)\s*=\s*("[^"]*"|\[[^\]]*\]|[\w.-]+)/g)) {
    fields.set(m[1], m[2]);
  }
  return fields;
}

// --- Stage ------------------------------------------------------------------

copyTracked('crates/bl-r', pkg, (rel) => rel.startsWith('src/rust/target/'));
for (const dir of needed) {
  const dest = path.join(rust, 'crates', dir);
  copyTracked(`crates/${dir}`, dest, (rel) => /^(tests|benches|examples)\//.test(rel));
  fs.writeFileSync(path.join(dest, 'Cargo.toml'), standalone(readManifest(dir)));
}
// bl-embed compiles in the packages a release ships beside `bl`, from
// ../../packages relative to the crate: their manifests and sources only.
copyTracked('packages', path.join(rust, 'packages'), (rel) => !/^[^/]+\/(biolang\.toml|src\/.*\.bl)$/.test(rel));
const rToml = path.join(rust, 'Cargo.toml');
fs.writeFileSync(
  rToml,
  fs
    .readFileSync(rToml, 'utf8')
    .replace(/\r\n/g, '\n')
    .replace(/path = "\.\.\/\.\.\/\.\.\/([^"]+)"/g, 'path = "crates/$1"'),
);

console.error(`engine crates: ${[...needed].sort().join(' ')}`);
console.error('vendoring crates.io dependencies...');
run('cargo', ['vendor', '--quiet', '--manifest-path', rToml, path.join(rust, 'vendor')], {
  stdio: ['ignore', 'ignore', 'inherit'],
});
// Their licences, from the Cargo.lock that vendoring wrote and the package carries.
writeLicences(path.join(pkg, 'inst', LICENCES), { manifest: rToml });
// cargo vendor copies every platform's import libraries, a third of the
// package. R builds for Linux, macOS and 64-bit Windows with the GNU
// toolchain (Rtools), so the libraries for 32-bit, MSVC and ARM Windows are
// never linked; their crates keep their manifests (Cargo still resolves
// them) but lose their lib folders, and their checksums stop listing files.
const vendor = path.join(rust, 'vendor');
const otherWindows =
  /^(windows_(i686_gnu|i686_gnullvm|i686_msvc|x86_64_msvc|x86_64_gnullvm|aarch64_msvc|aarch64_gnullvm)|winapi-i686-pc-windows-gnu)(-[\d.]+)?$/;
let trimmed = 0;
for (const crate of fs.readdirSync(vendor)) {
  if (!otherWindows.test(crate)) continue;
  const lib = path.join(vendor, crate, 'lib');
  if (!fs.existsSync(lib)) continue;
  for (const f of fs.readdirSync(lib)) trimmed += fs.statSync(path.join(lib, f)).size;
  fs.rmSync(lib, { recursive: true });
  const sums = path.join(vendor, crate, '.cargo-checksum.json');
  const json = JSON.parse(fs.readFileSync(sums, 'utf8'));
  json.files = {};
  fs.writeFileSync(sums, JSON.stringify(json));
}
console.error(`left out ${(trimmed / 1e6).toFixed(0)} MB of import libraries for other Windows targets`);

// R CMD build drops some files (.gitignore and the like) and warns about
// long paths, and cargo checks every vendored file, so the crates travel as
// one archive that the Makevars unpack before building.
run('tar', ['-cJf', 'vendor.tar.xz', 'vendor'], { cwd: rust, stdio: ['ignore', 'ignore', 'inherit'] });
fs.rmSync(vendor, { recursive: true });

fs.mkdirSync(out, { recursive: true });
const rCmd = process.platform === 'win32' ? 'R.exe' : 'R';
run(rCmd, ['CMD', 'build', '--no-build-vignettes', '--no-manual', pkg], {
  cwd: out,
  stdio: ['ignore', 'inherit', 'inherit'],
});
const tarball = fs.readdirSync(out).filter((f) => /^biolang_.*\.tar\.gz$/.test(f)).sort().pop();
const size = fs.statSync(path.join(out, tarball)).size;
console.log(`${path.join(out, tarball)} (${(size / 1e6).toFixed(1)} MB)`);
