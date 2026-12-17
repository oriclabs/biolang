// The JavaScript layer against the real engine (through test/native-library.mjs):
// the shared cases every SDK runs (sdk/conformance/cases.json), each call
// step also through its generated method, and interrupting an async call.
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { test } from 'node:test';

// lib/index.js needs React Native; its parts do not.
import { BUILTIN_METHODS } from '../lib/builtins.g.js';
import { PACKAGE_METHODS } from '../lib/packages.g.js';
import { BioLang, BioLangError, packageAlias } from '../lib/session.js';
import { BioOpaqueValue, dna } from '../lib/values.js';
import { decode, parseJson } from '../lib/wire.js';
import { loadNative } from './native-library.mjs';

const { native, why } = loadNative();
const cases = JSON.parse(readFileSync(new URL('../../conformance/cases.json', import.meta.url), 'utf8'));
const methods = new Map(BUILTIN_METHODS.map(([method, builtin]) => [builtin, (bl, args) => bl[method](...args)]));
// A bundled package's function, called by its private name in a case
// (__bl_apis.ncbi_gene), also goes through its method (bl.apis.ncbiGene).
for (const [property, pkg, functions] of PACKAGE_METHODS) {
  for (const [method, name] of functions) methods.set(`__bl_${pkg}.${name}`, (bl, args) => bl[property][method](...args));
}
const wire = (json) => decode(parseJson(JSON.stringify(json)));

// Values compared as JavaScript values, sets without regard to order.
function same(actual, expected) {
  if (expected instanceof Set) {
    return actual instanceof Set && actual.size === expected.size
      && [...expected].every((e) => [...actual].some((a) => same(a, e)));
  }
  try {
    assert.deepStrictEqual(actual, expected);
    return true;
  } catch {
    return false;
  }
}

for (const testCase of cases.cases) {
  test(`conformance: ${testCase.name}`, { skip: why ?? false }, () => {
    const bl = new BioLang(native, { onOutput: () => {} });
    try {
      for (const step of testCase.steps) {
        if (step.wire_only) continue;
        const outcomes = [];
        if (step.eval !== undefined) outcomes.push(bl.run(step.eval));
        else {
          const attempt = (f) => {
            try {
              return { ok: true, value: f(), output: null, error: null };
            } catch (e) {
              if (!(e instanceof BioLangError)) throw e;
              return { ok: false, value: null, output: e.output, error: { kind: e.kind, message: e.message } };
            }
          };
          if (step.call !== undefined) {
            const args = (step.args ?? []).map(wire);
            outcomes.push(attempt(() => bl.callValue(step.call, args)));
            const method = methods.get(step.call);
            if (method) outcomes.push(attempt(() => method(bl, args)));
          } else if (step.set !== undefined) {
            outcomes.push(attempt(() => (bl.setValue(step.set, wire(step.value)), null)));
          } else if (step.release !== undefined) {
            outcomes.push(attempt(() => (bl.release(new BioOpaqueValue('', '', step.release)), null)));
          } else if (step.get !== undefined) {
            outcomes.push(attempt(() => bl.getValue(step.get)));
          }
        }
        const expect = step.expect;
        for (const got of outcomes) {
          const label = JSON.stringify(step);
          assert.equal(got.ok, expect.ok, `${label}: ${JSON.stringify(got.error)}`);
          if ('value' in expect && expect.ok) assert.ok(same(got.value, wire(expect.value)), `${label}: got ${String(got.value)}`);
          if ('output' in expect && got.output !== null) assert.equal(got.output, expect.output, label);
          if (expect.error_kind) assert.equal(got.error.kind, expect.error_kind, label);
          if (expect.error_contains) assert.ok(got.error.message.includes(expect.error_contains), `${label}: ${got.error.message}`);
        }
      }
    } finally {
      bl.dispose();
    }
  });
}

test('builtin methods and values against the engine', { skip: why ?? false }, () => {
  const printed = [];
  const bl = new BioLang(native, { onOutput: (t) => printed.push(t) });
  try {
    assert.equal(bl.runtimeVersion(), JSON.parse(readFileSync(new URL('../package.json', import.meta.url), 'utf8')).version);
    assert.ok(Math.abs(bl.gcContent(dna('ATGCGC')) - 2 / 3) < 1e-12);
    assert.equal(String(bl.reverseComplement(dna('ATGCCA'))), 'TGGCAT');
    assert.deepEqual(bl.evalValue('import "statistics" as stat\nstat.bonferroni([0.01, 0.02])'), [0.02, 0.04]);
    assert.equal(bl.evalValue('2 ** 62'), 2n ** 62n);
    bl.println('hello', 1);
    assert.deepEqual(printed, ['hello 1\n']);
    assert.throws(() => bl.mean('not a list'), (e) => e instanceof BioLangError && e.kind === 'TypeError');
  } finally {
    bl.dispose();
  }
});

test('a value with no JavaScript form keeps its fields and goes back', { skip: why ?? false }, () => {
  const bl = new BioLang(native, { onOutput: () => {} });
  try {
    const variant = bl.evalValue('variant("chr1", 100, "A", "G")');
    assert.ok(variant instanceof BioOpaqueValue);
    assert.equal(variant.type, 'Variant');
    assert.equal(variant.fields.pos, 100);
    assert.equal(bl.isSnp(variant), true);
    const inList = bl.callValue('len', [[variant, variant]]);
    assert.equal(inList, 2);
    bl.release(variant);
    const gone = (e) => e instanceof BioLangError && e.kind === 'ArgumentError';
    assert.throws(() => bl.isSnp(variant), gone);
    assert.throws(() => bl.release(variant), gone);
  } finally {
    bl.dispose();
  }
});

test('releaseAll frees what a batch holds', { skip: why ?? false }, () => {
  const bl = new BioLang(native, { onOutput: () => {} });
  try {
    const batch = bl.evalValue('[variant("chr1", 100, "A", "G"), {v: variant("chr2", 5, "C", "T"), n: 7}]');
    assert.equal(bl.releaseAll(batch), 2);
    assert.throws(() => bl.isSnp(batch[0]), (e) => e instanceof BioLangError && e.kind === 'ArgumentError');
    assert.equal(bl.releaseAll(batch), 0);
    assert.equal(bl.releaseAll([1, 'a', null]), 0);
  } finally {
    bl.dispose();
  }
});

test('an async call can be interrupted, and the session goes on', { skip: why ?? false }, async () => {
  const bl = new BioLang(native, { onOutput: () => {} });
  try {
    const running = bl.evalValueAsync('let n = 0\nwhile true { n = n + 1 }');
    await new Promise((resolve) => setTimeout(resolve, 300));
    bl.interrupt();
    await assert.rejects(running, (e) => e instanceof BioLangError && e.kind === 'Interrupted');
    assert.equal(await bl.callValueAsync('len', [[1, 2, 3]]), 3);
  } finally {
    bl.dispose();
  }
});

test('a registered package is used by name, within what it declares', { skip: why ?? false }, () => {
  const bl = new BioLang(native, { onOutput: () => {} });
  try {
    const name = bl.registerPackage({
      schema: 1, name: 'rn_calc', version: '0.1.0', capabilities: [],
      modules: {
        rn_calc: 'import "rn_calc/src/h" as h\nfn twice(x) { h.dbl(x) }\nfn peek(p) { read_text(p) }\n',
        'rn_calc/src/h': 'fn dbl(x) { x * 2 }\n',
      },
    });
    assert.equal(name, 'rn_calc');
    const calc = bl.use('rn_calc');
    assert.equal(calc.twice(21), 42);
    assert.deepEqual(calc.functions().sort(), ['peek', 'twice']);
    assert.throws(() => calc.peek('package.json'), (e) => e instanceof BioLangError && e.kind === 'PermissionDenied');
    bl.registerPackage('{"schema":1,"name":"rn_calc","version":"0.2.0","modules":{"rn_calc":"fn twice(x) { x * 3 }"}}');
    assert.equal(calc.twice(2), 6);
    assert.throws(
      () => bl.registerPackage('{"schema":1,"name":"rn_new","version":"1","biolang":">=99","modules":{"rn_new":"1"}}'),
      (e) => e instanceof BioLangError && e.kind === 'PackageError',
    );
    assert.throws(() => bl.use('apis" as x'), TypeError);
    assert.ok(bl.use('apis').functions().includes('ncbi_gene'));
  } finally {
    bl.dispose();
  }
});

test('each package has an alias of its own', () => {
  for (const [name, alias] of Object.entries(cases.package_aliases.names)) assert.equal(packageAlias(name), alias, name);
});
