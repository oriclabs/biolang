/**
 * How values cross between a page and BioLangWorker. BioLang's own values
 * (tables, sequences, matrices, Int64 as BigInt, Map, Set, RegExp, ...) go
 * in the tagged form of values.js, as they lose their classes in a message;
 * the rest (numbers, text, typed arrays, Blob and File) goes as it is.
 */
import {
  BioEnumValue, BioIntervalValue, BioKmerValue, BioMatrixValue, BioQualityValue,
  BioRangeValue, BioSequenceValue, BioTableValue, decodeBioValue, encodeBioValue,
} from "./values.js";

const TAGGED = [
  BioEnumValue, BioIntervalValue, BioKmerValue, BioMatrixValue, BioQualityValue,
  BioRangeValue, BioSequenceValue, BioTableValue, Map, Set, RegExp,
];

const asIs = (value) => ArrayBuffer.isView(value) || value instanceof ArrayBuffer
  || (typeof Blob !== "undefined" && value instanceof Blob);

/** A value as it goes into a message. */
export function wire(value) {
  if (typeof value === "bigint") return encodeBioValue(value);
  if (value === null || typeof value !== "object" || asIs(value)) return value;
  if (TAGGED.some((type) => value instanceof type)) return encodeBioValue(value);
  if (Array.isArray(value)) return value.map(wire);
  const out = {};
  for (const [key, item] of Object.entries(value)) out[key] = wire(item);
  return out;
}

/** A value as it came out of a message. */
export function unwire(value) {
  if (value === null || typeof value !== "object" || asIs(value)) return value;
  if (Array.isArray(value)) return value.map(unwire);
  if (Object.hasOwn(value, "__biolangType")) return decodeBioValue(value);
  const out = {};
  for (const [key, item] of Object.entries(value)) out[key] = unwire(item);
  return out;
}
