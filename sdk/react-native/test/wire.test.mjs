// The wire format, read and written (src/wire.ts).
import assert from 'node:assert/strict';
import { test } from 'node:test';

// lib/index.js needs React Native; its parts do not.
import { BioMatrixValue, BioOpaqueValue, BioSequenceValue, BioTableValue, dna, float, table } from '../lib/values.js';
import { decodeResult, encode } from '../lib/wire.js';

const value = (wire) => decodeResult(`{"ok":true,"value":${wire},"output":""}`).value;

test('an Int and a Float stay apart, and a large Int stays exact', () => {
  assert.equal(value('3'), 3);
  assert.equal(value('3.0'), 3);
  assert.equal(value('9007199254740993'), 9007199254740993n);
  assert.equal(value('-9223372036854775808'), -9223372036854775808n);
  assert.equal(value('1e3'), 1000);
  assert.ok(Number.isNaN(value('{"$float":"NaN"}')));
  assert.equal(value('{"$float":"-Infinity"}'), -Infinity);
  assert.equal(encode(3), '3');
  assert.equal(encode(2.5), '2.5');
  assert.equal(encode(float(2)), '2.0');
  assert.equal(encode(-0), '-0.0');
  assert.equal(encode(NaN), '{"$float":"NaN"}');
  assert.equal(encode(2n ** 62n), '4611686018427387904');
  assert.throws(() => encode(2n ** 63n), RangeError);
});

test('tagged values become classes, and go back the same way', () => {
  const seq = value('{"$dna":"ACGT"}');
  assert.ok(seq instanceof BioSequenceValue);
  assert.equal(seq.kind, 'dna');
  assert.equal(encode(seq), '{"$dna":"ACGT"}');
  assert.equal(encode(dna('AC')), '{"$dna":"AC"}');

  const t = value('{"$table":{"columns":["gene","n"],"rows":[["TP53",1],["MYC",2]]}}');
  assert.ok(t instanceof BioTableValue);
  assert.deepEqual(t.column('n'), [1, 2]);
  assert.deepEqual(t.toRows()[1], { gene: 'MYC', n: 2 });
  assert.equal(encode(t), '{"$table":{"columns":["gene","n"],"rows":[["TP53",1],["MYC",2]]}}');
  assert.throws(() => table(['a'], [[1, 2]]), TypeError);

  const m = value('{"$matrix":{"nrow":2,"ncol":2,"data":[1.0,2.0,3.0,{"$float":"NaN"}],"row_names":["a","b"]}}');
  assert.ok(m instanceof BioMatrixValue);
  assert.equal(m.at(1, 0), 3);
  assert.deepEqual(m.rowNames, ['a', 'b']);
  assert.equal(encode(m), '{"$matrix":{"nrow":2,"ncol":2,"data":[1.0,2.0,3.0,{"$float":"NaN"}],"row_names":["a","b"]}}');

  assert.deepEqual(value('{"$set":[1,2]}'), new Set([1, 2]));
  assert.equal(encode(new Set(['a'])), '{"$set":["a"]}');
  assert.deepEqual(value('{"$map":{"a":1}}'), new Map([['a', 1]]));
  assert.equal(encode(new Map([['a', 1]])), '{"$map":{"a":1}}');
  assert.deepEqual(value('{"$tuple":[1,"a"]}'), [1, 'a']);

  const opaque = value('{"$opaque":{"type":"Stream","text":"<stream>"}}');
  assert.ok(opaque instanceof BioOpaqueValue);
  assert.throws(() => encode(opaque), /no wire form/);
});

test('records: plain objects, with a $ key wrapped, and __proto__ kept as a key', () => {
  assert.deepEqual(value('{"gene":"TP53","hits":[1,2]}'), { gene: 'TP53', hits: [1, 2] });
  assert.deepEqual(value('{"$record":{"$id":1}}'), { $id: 1 });
  assert.equal(encode({ $id: 1, name: 'x' }), '{"$record":{"$id":1,"name":"x"}}');
  const proto = value('{"__proto__":{"polluted":true}}');
  assert.equal(Object.getPrototypeOf(proto), Object.prototype);
  assert.deepEqual(Object.keys(proto), ['__proto__']);
  assert.equal({}.polluted, undefined);
});

test('what has no BioLang value is refused', () => {
  assert.throws(() => encode(() => 1), TypeError);
  assert.throws(() => encode(new Date()), TypeError);
  const loop = [];
  loop.push(loop);
  assert.throws(() => encode(loop), /contains itself/);
  assert.equal(encode(new Float64Array([1, 2.5])), '[1.0,2.5]');
  assert.equal(encode(new Int32Array([1, 2])), '[1,2]');
  assert.equal(encode('é"\n'), '"é\\"\\n"');
});

test('results: errors carry their kind, and bad JSON is refused', () => {
  const failed = decodeResult('{"ok":false,"error":{"kind":"NameError","message":"x"},"output":"a"}');
  assert.deepEqual(failed, { ok: false, value: null, output: 'a', error: { kind: 'NameError', message: 'x' } });
  assert.throws(() => decodeResult('{"ok":true,'), SyntaxError);
  assert.throws(() => decodeResult('[1]'), SyntaxError);
  assert.equal(value('"a\\u00e9\\\\"'), 'aé\\');
});

test('a table keeps its variable dictionary, and sends it back', () => {
  const wire =
    '{"$table":{"columns":["code"],"rows":[[1],[99]],"meta":{"dataset_label":null,"columns":{"code":{"label":"Code","value_labels":{},"missing":[99,{"low":900.0,"high":999.0}],"measure":null}}}}}';
  const t = value(wire);
  assert.equal(t.meta.columns.code.label, 'Code');
  assert.equal(encode(t), wire.replace('900.0', '900').replace('999.0', '999'));
  assert.equal(encode(new BioTableValue(['a'], [[1]])), '{"$table":{"columns":["a"],"rows":[[1]]}}');
});
