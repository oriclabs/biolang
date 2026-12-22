// The C library's JSON wire format (crates/bl-ffi/README.md), read and
// written. JSON.parse cannot be used to read it: it makes `3` and `3.0` the
// same number, where BioLang has an Int and a Float, and rounds Ints past
// 2^53. So results are read by the small parser below: a number without a
// fraction or exponent is an Int (a bigint when it is too large to be exact
// as a number), any other is a Float.

import {
  BioFloat,
  BioMatrixValue,
  BioOpaqueValue,
  BioSequenceValue,
  BioTableValue,
  type BioJsValue,
} from './values';

/** What one call to the library gave back. */
export interface WireResult {
  /** True when the call succeeded. */
  ok: boolean;
  /** The value it gave; null when it failed. */
  value: BioJsValue;
  /** What it printed. */
  output: string;
  /** Why it failed, or null. */
  error: { kind: string; message: string } | null;
}

// A parsed JSON number keeps whether it was written as an integer.
class Integer {
  constructor(readonly text: string) {}
}

type Json = null | boolean | string | number | Integer | Json[] | { [key: string]: Json };

/** Parses JSON text, keeping integers apart from other numbers. */
export function parseJson(text: string): Json {
  let i = 0;
  const fail = (what: string): never => {
    throw new SyntaxError(`BioLang: bad JSON from the library (${what} at ${i})`);
  };
  const space = () => {
    while (i < text.length && ' \t\n\r'.includes(text[i] as string)) i++;
  };
  const value = (): Json => {
    space();
    const c = text[i];
    if (c === '{') {
      i++;
      const object: { [key: string]: Json } = {};
      space();
      if (text[i] === '}') {
        i++;
        return object;
      }
      for (;;) {
        space();
        if (text[i] !== '"') fail('expected a key');
        const key = string();
        space();
        if (text[i] !== ':') fail('expected :');
        i++;
        // defineProperty, so a key named __proto__ is a key.
        Object.defineProperty(object, key, { value: value(), enumerable: true, writable: true, configurable: true });
        space();
        if (text[i] === ',') {
          i++;
          continue;
        }
        if (text[i] === '}') {
          i++;
          return object;
        }
        fail('expected , or }');
      }
    }
    if (c === '[') {
      i++;
      const array: Json[] = [];
      space();
      if (text[i] === ']') {
        i++;
        return array;
      }
      for (;;) {
        array.push(value());
        space();
        if (text[i] === ',') {
          i++;
          continue;
        }
        if (text[i] === ']') {
          i++;
          return array;
        }
        fail('expected , or ]');
      }
    }
    if (c === '"') return string();
    if (text.startsWith('true', i)) {
      i += 4;
      return true;
    }
    if (text.startsWith('false', i)) {
      i += 5;
      return false;
    }
    if (text.startsWith('null', i)) {
      i += 4;
      return null;
    }
    const match = /^-?(?:0|[1-9]\d*)(\.\d+)?([eE][+-]?\d+)?/.exec(text.slice(i, i + 400));
    if (!match) return fail('unexpected character');
    i += match[0].length;
    return match[1] === undefined && match[2] === undefined ? new Integer(match[0]) : Number(match[0]);
  };
  const string = (): string => {
    const start = i;
    i++;
    while (i < text.length && text[i] !== '"') i += text[i] === '\\' ? 2 : 1;
    if (i >= text.length) fail('unterminated string');
    i++;
    return JSON.parse(text.slice(start, i)) as string;
  };
  const result = value();
  space();
  if (i !== text.length) fail('trailing text');
  return result;
}

const isRecord = (json: Json): json is { [key: string]: Json } =>
  json !== null && typeof json === 'object' && !Array.isArray(json) && !(json instanceof Integer);

function integer(text: string): number | bigint {
  const n = Number(text);
  return Number.isSafeInteger(n) ? n : BigInt(text);
}

function number(json: Json): number {
  if (typeof json === 'number') return json;
  if (json instanceof Integer) return Number(json.text);
  if (isRecord(json) && typeof json.$float === 'string') return floatTag(json.$float);
  throw new TypeError('BioLang: expected a number in the wire value');
}

function floatTag(text: string): number {
  switch (text) {
    case 'NaN':
      return NaN;
    case 'Infinity':
      return Infinity;
    case '-Infinity':
      return -Infinity;
    default:
      throw new TypeError(`BioLang: $float is NaN, Infinity or -Infinity, not ${text}`);
  }
}

function fields(json: { [key: string]: Json }): { [key: string]: BioJsValue } {
  const out: { [key: string]: BioJsValue } = {};
  for (const [key, item] of Object.entries(json)) {
    Object.defineProperty(out, key, { value: decode(item), enumerable: true, writable: true, configurable: true });
  }
  return out;
}

/** A wire value (parsed by parseJson) as a JavaScript value. */
export function decode(json: Json): BioJsValue {
  if (json === null || typeof json === 'boolean' || typeof json === 'string' || typeof json === 'number') return json;
  if (json instanceof Integer) return integer(json.text);
  if (Array.isArray(json)) return json.map(decode);
  // A value the session keeps. (A record with a key of this name comes as $record.)
  if (json.$handle instanceof Integer) {
    return new BioOpaqueValue(
      String(json.type ?? ''),
      String(json.text ?? ''),
      Number(json.$handle.text),
      isRecord(json.fields ?? null) ? fields(json.fields as { [key: string]: Json }) : null,
    );
  }
  const keys = Object.keys(json);
  const tag = keys.length === 1 && keys[0]!.startsWith('$') ? keys[0]! : null;
  if (tag === null) return fields(json);
  const body = json[tag] as Json;
  switch (tag) {
    case '$float':
      return floatTag(String(body));
    case '$dna':
      return new BioSequenceValue('dna', String(body));
    case '$rna':
      return new BioSequenceValue('rna', String(body));
    case '$protein':
      return new BioSequenceValue('protein', String(body));
    case '$set':
      return new Set((body as Json[]).map(decode));
    case '$tuple':
      return (body as Json[]).map(decode);
    case '$map':
      return new Map(Object.entries(body as { [key: string]: Json }).map(([k, v]) => [k, decode(v)]));
    case '$record':
      return fields(body as { [key: string]: Json });
    case '$table': {
      const t = body as { columns: string[]; rows: Json[][]; meta?: Json };
      // The dictionary is decoded like any value, so it goes back as it came.
      const meta = t.meta === undefined ? undefined : (decode(t.meta) as Record<string, unknown>);
      return new BioTableValue(t.columns, t.rows.map((row) => row.map(decode)), meta);
    }
    case '$matrix': {
      const m = body as { [key: string]: Json };
      return new BioMatrixValue({
        nrow: number(m.nrow as Json),
        ncol: number(m.ncol as Json),
        data: (m.data as Json[]).map(number),
        rowNames: (m.row_names as string[] | undefined) ?? null,
        columnNames: (m.col_names as string[] | undefined) ?? null,
        levels: (m.levels as { [factor: string]: string[] } | undefined) ?? null,
      });
    }
    case '$opaque': {
      const o = body as { type?: string; text?: string };
      return new BioOpaqueValue(String(o.type ?? ''), String(o.text ?? ''));
    }
    default:
      // Not a tag the library writes: a record with one key.
      return fields(json);
  }
}

/** The library's JSON result text, read. */
export function decodeResult(text: string): WireResult {
  const json = parseJson(text);
  if (!isRecord(json) || typeof json.ok !== 'boolean') {
    throw new SyntaxError('BioLang: the library returned something other than a result');
  }
  const error = isRecord(json.error as Json) ? (json.error as { kind?: Json; message?: Json }) : null;
  return {
    ok: json.ok,
    value: json.ok ? decode((json.value ?? null) as Json) : null,
    output: typeof json.output === 'string' ? json.output : '',
    error: json.ok
      ? null
      : { kind: String(error?.kind ?? 'Error'), message: String(error?.message ?? '') },
  };
}

const I64_MIN = -(2n ** 63n);
const I64_MAX = 2n ** 63n - 1n;

function floatText(n: number): string {
  if (Number.isNaN(n)) return '{"$float":"NaN"}';
  if (n === Infinity) return '{"$float":"Infinity"}';
  if (n === -Infinity) return '{"$float":"-Infinity"}';
  if (Object.is(n, -0)) return '-0.0';
  const text = String(n);
  // Whole: written with a fraction, so it stays a Float.
  return /[.eE]/.test(text) ? text : `${text}.0`;
}

function intText(n: bigint): string {
  if (n < I64_MIN || n > I64_MAX) throw new RangeError(`BioLang: ${n} is outside a BioLang Int (64-bit)`);
  return n.toString();
}

function plainObject(value: object): boolean {
  const proto = Object.getPrototypeOf(value);
  return proto === Object.prototype || proto === null;
}

/**
 * A JavaScript value as wire text. A whole number is an Int and any other
 * a Float (wrap it with float() to send a whole one as a Float); a bigint is
 * an Int; arrays are lists and plain objects records.
 */
export function encode(value: unknown, seen: Set<object> = new Set()): string {
  if (value === null || value === undefined) return 'null';
  switch (typeof value) {
    case 'boolean':
      return value ? 'true' : 'false';
    case 'string':
      return JSON.stringify(value);
    case 'bigint':
      return intText(value);
    case 'number':
      if (Number.isInteger(value) && !Object.is(value, -0)) {
        return Number.isSafeInteger(value) ? String(value) : intText(BigInt(value));
      }
      return floatText(value);
    case 'object':
      break;
    default:
      throw new TypeError(`BioLang: a ${typeof value} has no BioLang value`);
  }
  const object = value as object;
  if (object instanceof BioFloat) return floatText(object.value);
  if (object instanceof BioSequenceValue) return `{${JSON.stringify(`$${object.kind}`)}:${JSON.stringify(object.data)}}`;
  if (object instanceof BioOpaqueValue) {
    if (object.handle !== null) return `{"$handle":${object.handle}}`;
    throw new TypeError(`BioLang: a ${object.type} has no wire form and cannot be sent back`);
  }
  if (seen.has(object)) throw new TypeError('BioLang: a value that contains itself cannot be sent');
  seen.add(object);
  try {
    if (object instanceof BioTableValue) {
      return `{"$table":{"columns":${JSON.stringify(object.columns)},"rows":[${object.rows
        .map((row) => `[${row.map((v) => encode(v, seen)).join(',')}]`)
        .join(',')}]${object.meta === undefined ? '' : `,"meta":${encode(object.meta as BioJsValue, seen)}`}}}`;
    }
    if (object instanceof BioMatrixValue) {
      const parts = [
        `"nrow":${object.nrow}`,
        `"ncol":${object.ncol}`,
        `"data":[${Array.from(object.data, floatText).join(',')}]`,
      ];
      if (object.rowNames) parts.push(`"row_names":${JSON.stringify(object.rowNames)}`);
      if (object.columnNames) parts.push(`"col_names":${JSON.stringify(object.columnNames)}`);
      if (object.levels) parts.push(`"levels":${JSON.stringify(object.levels)}`);
      return `{"$matrix":{${parts.join(',')}}}`;
    }
    if (Array.isArray(object)) return `[${object.map((v) => encode(v, seen)).join(',')}]`;
    if (object instanceof Set) return `{"$set":[${[...object].map((v) => encode(v, seen)).join(',')}]}`;
    if (object instanceof Map) {
      const entries = [...object].map(([k, v]) => {
        if (typeof k !== 'string') throw new TypeError('BioLang: a Map sent to BioLang has string keys');
        return `${JSON.stringify(k)}:${encode(v, seen)}`;
      });
      return `{"$map":{${entries.join(',')}}}`;
    }
    if (object instanceof Float64Array || object instanceof Float32Array) {
      return `[${Array.from(object, floatText).join(',')}]`;
    }
    if (ArrayBuffer.isView(object) && !(object instanceof DataView)) {
      // Integer typed arrays (and BigInt64Array): a list of Ints.
      return `[${Array.from(object as unknown as ArrayLike<number | bigint>, (n) => encode(n, seen)).join(',')}]`;
    }
    if (!plainObject(object)) {
      throw new TypeError(`BioLang: a ${object.constructor?.name ?? 'object'} has no BioLang value`);
    }
    const entries = Object.entries(object);
    const body = entries.map(([k, v]) => `${JSON.stringify(k)}:${encode(v, seen)}`).join(',');
    // A key that starts with $ would read as a tag: wrap the record.
    return entries.some(([k]) => k.startsWith('$')) ? `{"$record":{${body}}}` : `{${body}}`;
  } finally {
    seen.delete(object);
  }
}
