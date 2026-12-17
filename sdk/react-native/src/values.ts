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
  /** Which kind of sequence it is. */
  readonly kind: 'dna' | 'rna' | 'protein';
  /** Its letters. */
  readonly data: string;

  /** A sequence of this kind; dna(), rna() and protein() are shorter. */
  constructor(kind: 'dna' | 'rna' | 'protein', data: string) {
    if (kind !== 'dna' && kind !== 'rna' && kind !== 'protein') {
      throw new TypeError(`a sequence is dna, rna or protein, not ${String(kind)}`);
    }
    this.kind = kind;
    this.data = String(data);
  }

  /** The number of letters. */
  get length(): number {
    return this.data.length;
  }

  /** Its letters. */
  toString(): string {
    return this.data;
  }
}

/** A table: column names, and rows of values in that order. */
export class BioTableValue {
  /** The column names, in order. */
  readonly columns: readonly string[];
  /** The rows, each with one value per column. */
  readonly rows: BioJsValue[][];
  /**
   * The table's variable dictionary, or undefined: variable and value labels, user-missing
   * codes and measurement levels, as `set_missing`, `set_var_label` and the like set them or
   * SPSS, Stata and SAS files give them. It goes back to BioLang with the table, so a later
   * `col_mean` still leaves out the missing codes. Its form, as JSON:
   * `{"dataset_label": ..., "columns": {"name": {"label": ..., "value_labels": {...},
   * "missing": [...], "measure": ...}}}`. Entries for columns the table no longer has are ignored.
   */
  readonly meta?: Record<string, unknown>;

  /** A table of these rows; throws a TypeError when a row has too few or too many values. */
  constructor(columns: string[], rows: BioJsValue[][], meta?: Record<string, unknown>) {
    for (const [i, row] of rows.entries()) {
      if (row.length !== columns.length) {
        throw new TypeError(`table row ${i} has ${row.length} values for ${columns.length} columns`);
      }
    }
    this.columns = Object.freeze([...columns]);
    this.rows = rows;
    if (meta !== undefined) this.meta = meta;
  }

  /** The number of rows. */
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
  /** The number of rows. */
  readonly nrow: number;
  /** The number of columns. */
  readonly ncol: number;
  /** The values, one row after another. */
  readonly data: Float64Array;
  /** The row names, or null. */
  readonly rowNames: string[] | null;
  /** The column names, or null. */
  readonly columnNames: string[] | null;
  /**
   * Of a design from modelMatrix(), the categories of each factor, the
   * reference first; null for any other matrix. A contrast with `versus`
   * needs them.
   */
  readonly levels: { [factor: string]: string[] } | null;

  /** A matrix of these values; throws a TypeError when there are not nrow x ncol of them. */
  constructor(value: {
    nrow: number;
    ncol: number;
    data: ArrayLike<number>;
    rowNames?: string[] | null;
    columnNames?: string[] | null;
    levels?: { [factor: string]: string[] } | null;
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
    this.levels = value.levels ?? null;
  }

  /** The number of rows and of columns. */
  get shape(): [number, number] {
    return [this.nrow, this.ncol];
  }

  /** The value in a row and column, both counted from 0. */
  at(row: number, column: number): number {
    return this.data[row * this.ncol + column] as number;
  }

  /** A copy of one row, counted from 0. */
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

  /** Made by the package for a value the engine gives out. */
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

  /** How BioLang prints the value. */
  toString(): string {
    return this.text;
  }
}

/**
 * A number to send as a Float even when it is whole: `float(2)` is BioLang's
 * `2.0`, where a plain `2` is the Int `2`.
 */
export class BioFloat {
  /** The number. */
  readonly value: number;

  /** Wraps a number; float() is shorter. */
  constructor(value: number) {
    this.value = Number(value);
  }

  /** The number, so it works in arithmetic. */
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
