// BioLang values in JavaScript, as src/wire.ts reads them from the C
// library's JSON wire format and writes them back. Plain JSON types map to
// themselves; the rest are the classes below, named as in the `biolang` npm
// package where it has the same idea.

/** A BioLang value in JavaScript. */
export type BioJsValue =
  | null
  | boolean
  | number
  | bigint
  | string
  | BioJsValue[]
  | { [key: string]: BioJsValue }
  | Map<string, BioJsValue>
  | Set<BioJsValue>
  | BioSequenceValue
  | BioTableValue
  | BioMatrixValue
  | BioOpaqueValue;

/** A DNA, RNA or protein sequence. BioLang checks its letters. */
export class BioSequenceValue {
  readonly kind: 'dna' | 'rna' | 'protein';
  readonly data: string;

  constructor(kind: 'dna' | 'rna' | 'protein', data: string) {
    if (kind !== 'dna' && kind !== 'rna' && kind !== 'protein') {
      throw new TypeError(`a sequence is dna, rna or protein, not ${String(kind)}`);
    }
    this.kind = kind;
    this.data = String(data);
  }

  get length(): number {
    return this.data.length;
  }

  toString(): string {
    return this.data;
  }
}

/** A table: column names, and rows of values in that order. */
export class BioTableValue {
  readonly columns: readonly string[];
  readonly rows: BioJsValue[][];

  constructor(columns: string[], rows: BioJsValue[][]) {
    for (const [i, row] of rows.entries()) {
      if (row.length !== columns.length) {
        throw new TypeError(`table row ${i} has ${row.length} values for ${columns.length} columns`);
      }
    }
    this.columns = Object.freeze([...columns]);
    this.rows = rows;
  }

  get length(): number {
    return this.rows.length;
  }

  /** Each row as a record of column name to value. */
  toRows(): Array<Record<string, BioJsValue>> {
    return this.rows.map((row) => Object.fromEntries(this.columns.map((c, i) => [c, row[i] as BioJsValue])));
  }

  /** One column's values. */
  column(name: string): BioJsValue[] {
    const index = this.columns.indexOf(name);
    if (index < 0) throw new RangeError(`no column ${name}`);
    return this.rows.map((row) => row[index] as BioJsValue);
  }
}

/** A numeric matrix, row-major, with optional row and column names. */
export class BioMatrixValue {
  readonly nrow: number;
  readonly ncol: number;
  readonly data: Float64Array;
  readonly rowNames: string[] | null;
  readonly columnNames: string[] | null;

  constructor(value: {
    nrow: number;
    ncol: number;
    data: ArrayLike<number>;
    rowNames?: string[] | null;
    columnNames?: string[] | null;
  }) {
    const data = Float64Array.from(value.data);
    if (data.length !== value.nrow * value.ncol) {
      throw new TypeError(`a ${value.nrow} x ${value.ncol} matrix has ${value.nrow * value.ncol} values, not ${data.length}`);
    }
    this.nrow = value.nrow;
    this.ncol = value.ncol;
    this.data = data;
    this.rowNames = value.rowNames ?? null;
    this.columnNames = value.columnNames ?? null;
  }

  get shape(): [number, number] {
    return [this.nrow, this.ncol];
  }

  at(row: number, column: number): number {
    return this.data[row * this.ncol + column] as number;
  }

  row(index: number): Float64Array {
    return this.data.slice(index * this.ncol, (index + 1) * this.ncol);
  }
}

/**
 * A value with no JavaScript form, such as a variant, an interval, a stream
 * or a function: its type, how BioLang prints it, and its fields when it has
 * them. The session keeps the value under `handle`, so passing this back to
 * the same session (in a call or setValue) gives BioLang the value itself.
 * Handles last until the session's release() or dispose().
 */
export class BioOpaqueValue {
  /** The value's BioLang type: `Variant`, `Stream`, `Function`... */
  readonly type: string;
  /** How BioLang prints the value. */
  readonly text: string;
  /** The session's number for the value; null for one that cannot go back. */
  readonly handle: number | null;
  /** The value's fields, for reading; null when it has none. */
  readonly fields: { readonly [key: string]: BioJsValue } | null;

  constructor(
    type: string,
    text: string,
    handle: number | null = null,
    fields: { readonly [key: string]: BioJsValue } | null = null,
  ) {
    this.type = type;
    this.text = text;
    this.handle = handle;
    this.fields = fields;
  }

  toString(): string {
    return this.text;
  }
}

/**
 * A number to send as a Float even when it is whole: `float(2)` is BioLang's
 * `2.0`, where a plain `2` is the Int `2`.
 */
export class BioFloat {
  readonly value: number;

  constructor(value: number) {
    this.value = Number(value);
  }

  valueOf(): number {
    return this.value;
  }
}

/** A DNA sequence. */
export const dna = (data: string): BioSequenceValue => new BioSequenceValue('dna', data);
/** An RNA sequence. */
export const rna = (data: string): BioSequenceValue => new BioSequenceValue('rna', data);
/** A protein sequence. */
export const protein = (data: string): BioSequenceValue => new BioSequenceValue('protein', data);
/** A number sent as a Float, even when whole. */
export const float = (value: number): BioFloat => new BioFloat(value);
/** A table from column names and rows. */
export const table = (columns: string[], rows: BioJsValue[][]): BioTableValue => new BioTableValue(columns, rows);
