// The BioLang class (src/session.ts) over a fake native module that
// records what it is asked and answers from a script.
import assert from 'node:assert/strict';
import { test } from 'node:test';

import { BioLang, BioLangError, INTERFACE_VERSION } from '../lib/session.js';
import { BUILTIN_METHODS } from '../lib/builtins.g.js';
import { dna } from '../lib/values.js';

function fake(answers = {}) {
  const calls = [];
  const answer = (key) => answers[key] ?? '{"ok":true,"value":null,"output":""}';
  const native = {
    calls,
    version: () => '1.9.0',
    interfaceVersion: () => INTERFACE_VERSION,
    open: () => 7,
    close: (s) => (calls.push(['close', s]), 0),
    evaluate: (s, source) => (calls.push(['evaluate', s, source]), answer(source)),
    callFunction: (s, name, args) => (calls.push(['call', s, name, args]), answer(name)),
    getVariable: (s, name) => (calls.push(['get', s, name]), answer(`get ${name}`)),
    setVariable: (s, name, value) => (calls.push(['set', s, name, value]), answer(`set ${name}`)),
    evaluateAsync: async (s, source) => (calls.push(['evaluateAsync', s, source]), answer(source)),
    callFunctionAsync: async (s, name, args) => (calls.push(['callAsync', s, name, args]), answer(name)),
    interrupt: (s) => (calls.push(['interrupt', s]), 0),
    releaseHandle: (s, handle) => (calls.push(['releaseHandle', s, handle]), 0),
  };
  return native;
}

test('a session opens, calls with wire text, and disposes once', () => {
  const native = fake({ gc_content: '{"ok":true,"value":0.5,"output":""}' });
  const bl = new BioLang(native);
  assert.equal(bl.session, 7);
  assert.equal(bl.callValue('gc_content', [dna('ATGC')]), 0.5);
  assert.deepEqual(native.calls[0], ['call', 7, 'gc_content', '[{"$dna":"ATGC"}]']);
  bl.dispose();
  bl.dispose();
  assert.equal(native.calls.filter((c) => c[0] === 'close').length, 1);
  assert.ok(bl.disposed);
  assert.throws(() => bl.evalValue('1'), /disposed/);
});

test('a library speaking another interface is refused', () => {
  const native = fake();
  native.interfaceVersion = () => 2;
  assert.throws(() => new BioLang(native), /interface 2/);
});

test('a failure throws a BioLangError with its kind and output', () => {
  const native = fake({ nope: '{"ok":false,"error":{"kind":"NameError","message":"NameError: undefined variable nope"},"output":"before\\n"}' });
  const printed = [];
  const bl = new BioLang(native, { onOutput: (t) => printed.push(t) });
  assert.throws(() => bl.evalValue('nope'), (e) => {
    assert.ok(e instanceof BioLangError);
    assert.equal(e.kind, 'NameError');
    assert.equal(e.message, 'NameError: undefined variable nope');
    assert.equal(e.output, 'before\n');
    return true;
  });
  assert.deepEqual(printed, ['before\n']);
  const run = bl.run('nope');
  assert.equal(run.ok, false);
  assert.equal(run.error.kind, 'NameError');
  assert.equal(run.output, 'before\n');
});

test('builtin methods call their builtin, leaving off trailing undefined optionals', () => {
  const native = fake();
  const bl = new BioLang(native);
  bl.gcContent(dna('GCNN'));
  bl.gcContent(dna('GCNN'), { ambiguous: 'count' });
  bl.head([1, 2, 3], undefined);
  bl.max(3, 7, 5);
  bl.toStringBuiltin(5);
  assert.deepEqual(
    native.calls.map((c) => [c[2], c[3]]),
    [
      ['gc_content', '[{"$dna":"GCNN"}]'],
      ['gc_content', '[{"$dna":"GCNN"},{"ambiguous":"count"}]'],
      ['head', '[[1,2,3]]'],
      ['max', '[3,7,5]'],
      ['to_string', '[5]'],
    ],
  );
  // Every generated method is there, and none replaced the class's own.
  for (const [method] of BUILTIN_METHODS) assert.equal(typeof bl[method], 'function', method);
  assert.equal(BioLang.prototype.evalValue.length, 1);
});

test('async calls and interrupt reach the module', async () => {
  const native = fake({ '1 + 1': '{"ok":true,"value":2,"output":""}' });
  const bl = new BioLang(native);
  assert.equal(await bl.evalValueAsync('1 + 1'), 2);
  assert.equal((await bl.runAsync('1 + 1')).value, 2);
  bl.interrupt();
  assert.deepEqual(native.calls.at(-1), ['interrupt', 7]);
  bl.setValue('x', new Set([1]));
  assert.deepEqual(native.calls.at(-1), ['set', 7, 'x', '{"$set":[1]}']);
});
