/** A BioLang scalar in JavaScript: nil is null, an Int is a number (a bigint past 2 to the 53rd), a Float a number. */
export type BioInteropScalar = null | boolean | number | bigint | string;
/**
 * A BioLang value in JavaScript, as `evalValue()` and the builtin methods
 * return it and take it: a List is an array, a Record a plain object, a Map a
 * Map, a Set a Set and a Tuple a frozen array; the BioLang types JavaScript
 * has no type for are the classes of this module. A value too large to copy
 * stays in the session as a `BioValueHandle`.
 */
export type BioJsValue = BioInteropScalar | BioJsValue[] | { [key: string]: BioJsValue }
  | Map<string, BioJsValue> | Set<BioJsValue> | BioTableValue | BioMatrixValue
  | BioSequenceValue | BioQualityValue | BioRangeValue | BioIntervalValue
  | BioKmerValue | BioEnumValue | BioValueHandle;

/**
 * A BioLang table copied into JavaScript, as columns and rows. Each column is
 * also a property, unless its name is taken: `table.gene` is `table.column("gene")`.
 *
 * ```ts
 * const table = new BioTableValue(["gene", "n"], [["TP53", 3], ["BRCA1", 5]]);
 * bl.nrow(table);            // 2
 * table.toRows()[0].gene;    // "TP53"
 * ```
 */
export class BioTableValue {
  /** The column names, in order. */
  readonly columns: readonly string[];
  /** The rows, each a list of cells in column order. */
  readonly rows: BioJsValue[][];
  /**
   * The table's variable dictionary, when it has one: variable and value labels, user-missing
   * codes and measurement levels, as `set_missing`, `set_var_label` and the like set them or
   * SPSS, Stata and SAS files give them. It goes back to BioLang with the table, so a later
   * `col_mean` still leaves out the missing codes. Its form:
   * `{dataset_label, columns: {name: {label, value_labels, missing, measure}}}`. Entries for
   * columns the table no longer has are ignored.
   */
  meta?: Record<string, BioJsValue>;
  /** Makes a table from column names and rows, the rows copied, and optionally its dictionary. */
  constructor(columns: string[], rows: BioJsValue[][], meta?: Record<string, BioJsValue>);
  /** How many rows there are. */
  readonly length: number;
  /** The rows as objects keyed by column name; a missing cell is null. Iterating the table gives the same. */
  toRows(): Array<Record<string, BioJsValue>>;
  /**
   * The cells of one column, top to bottom.
   *
   * @throws Error for a column the table does not have.
   */
  column(name: string): BioJsValue[];
}

/**
 * A dense BioLang matrix copied into JavaScript, stored row by row.
 *
 * ```ts
 * const m = new BioMatrixValue({ nrow: 2, ncol: 2, data: Float64Array.of(1, 2, 3, 4) });
 * m.at(1, 0);   // 3
 * ```
 */
export class BioMatrixValue {
  /** How many rows. */
  readonly nrow: number;
  /** How many columns. */
  readonly ncol: number;
  /** The cells, row by row: cell (r, c) is data[r * ncol + c]. */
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
  readonly levels: Record<string, string[]> | null;
  /**
   * Makes a matrix from its shape and cells.
   *
   * @throws TypeError when data is not a Float64Array; RangeError when its length is not nrow times ncol.
   */
  constructor(value: {
    nrow: number; ncol: number; data: Float64Array;
    rowNames?: string[] | null; columnNames?: string[] | null;
    levels?: Record<string, string[]> | null;
  });
  /** The shape, as [nrow, ncol]. */
  readonly shape: [number, number];
  /** The cell at a row and column, counted from 0. */
  at(row: number, column: number): number;
  /** The cells, row by row (the same as `data`), as a handle of a large matrix gives them. */
  toFloat64Array(): Float64Array;
  /**
   * The rows as arrays of numbers. A large matrix comes as a handle, which has
   * the same `toArrays()`, `rowNames`, `columnNames` and `shape`.
   */
  toArrays(): number[][];
  /** A copy of one row, counted from 0. */
  row(index: number): Float64Array;
}

/**
 * A DNA, RNA or protein sequence, which keeps its kind: a string would go
 * back to BioLang as a Str. `toString()` gives the letters.
 *
 * ```ts
 * bl.gcContent(new BioSequenceValue("dna", "ATGC"));   // 0.5
 * ```
 */
export class BioSequenceValue {
  /** Whether it is DNA, RNA or protein. */
  readonly kind: "dna" | "rna" | "protein";
  /** The letters. */
  readonly data: string;
  /** Makes a sequence of a kind from its letters. */
  constructor(kind: "dna" | "rna" | "protein", data: string);
  /** How many letters. */
  readonly length: number;
  /** The letters. */
  toString(): string;
}

/** BioLang Phred quality scores, one byte a base, as in a FASTQ record. */
export class BioQualityValue {
  /** The scores (not offset by 33). */
  readonly data: Uint8Array;
  /**
   * Makes quality scores from bytes.
   *
   * @throws TypeError when data is not a Uint8Array.
   */
  constructor(data: Uint8Array);
  /** How many scores. */
  readonly length: number;
}

/** A BioLang k-mer: 1 to 32 bases of A, C, G and T. */
export class BioKmerValue {
  /** The bases. */
  readonly data: string;
  /**
   * Makes a k-mer from its bases.
   *
   * @throws TypeError for anything but 1 to 32 of A, C, G and T.
   */
  constructor(data: string);
  /** How many bases. */
  readonly length: number;
  /** The bases. */
  toString(): string;
}

/** A BioLang range of Ints, as `1..4` (end left out) or `1..=4` (end included). */
export class BioRangeValue {
  /** The first number. */
  readonly start: number | bigint;
  /** The end, included or not as inclusive says. */
  readonly end: number | bigint;
  /** Whether the end is in the range. */
  readonly inclusive: boolean;
  /** Makes a range; inclusive is false by default. */
  constructor(start: number | bigint, end: number | bigint, inclusive?: boolean);
}

/** A BioLang genomic interval: a chromosome, a start and end, and a strand. */
export class BioIntervalValue {
  /** The chromosome or contig name, such as chr17. */
  readonly chrom: string;
  /** Where it starts. */
  readonly start: number | bigint;
  /** Where it ends. */
  readonly end: number | bigint;
  /** The strand: +, - or . (unknown). */
  readonly strand: string;
  /** Makes an interval; the strand is . (unknown) by default. */
  constructor(chrom: string, start: number | bigint, end: number | bigint, strand?: string);
}

/** A value of an enum defined in BioLang code, such as `Shape.Circle(2.0)`. */
export class BioEnumValue {
  /** The name of the enum, such as Shape. */
  readonly enumName: string;
  /** The name of the variant, such as Circle. */
  readonly variant: string;
  /** The values the variant holds, in order. */
  readonly fields: BioJsValue[];
  /** Makes an enum value; it holds no values by default. */
  constructor(enumName: string, variant: string, fields?: BioJsValue[]);
}

/** Which part of a handle value `page()` reads. */
export interface BioValuePageOptions {
  /** The first row or item, counted from 0; 0 by default. */
  offset?: number;
  /** How many rows or items at most; 100 by default. */
  limit?: number;
}

/**
 * A value that stays in its session, because it is larger than
 * `maximumInlineBytes` or cannot be copied (a function, for one). Pass it
 * back to `callValue()` or a builtin method as it is. A table has `toRows()`
 * and `column()`, as a small one does, and a table or list can be used in
 * `for...of`; read parts of a value with `field()` and `page()`. Reading a property it does not have reads that
 * field: `handle.gene` is `handle.field("gene")`. A handle stops working when
 * its session is reset or disposed, or when it is disposed itself.
 */
export class BioValueHandle {
  /** The session that holds the value. */
  readonly session: number;
  /** The number of the value in that session. */
  readonly id: number;
  /** Which reset of the session the handle belongs to. */
  readonly generation: number;
  /** The BioLang type of the value, such as Table. */
  readonly valueType: string;
  /** How many items, for a list; else null. */
  readonly length: number | null;
  /** How many rows, for a table or matrix; else null. */
  readonly rows: number | null;
  /** How many columns, for a table or matrix; else null. */
  readonly columns: number | null;
  /** How many cells are not zero, for a sparse matrix; else null. */
  readonly nonZero: number | null;
  /** Whether dispose() was called. */
  readonly disposed: boolean;
  /** The shape as [rows, columns] for a table or matrix; else null. */
  readonly shape: [number, number] | null;
  /** Of a matrix, its row names, copied once and the same array after (null when it has none), as a small matrix has them; else the field rowNames. */
  readonly rowNames: any;
  /** Of a matrix, its column names, copied once and the same array after (null when it has none), as a small matrix has them; else the field columnNames. */
  readonly columnNames: any;
  /**
   * The rows of a matrix as arrays of numbers, copied, as `toArrays()` of a
   * small matrix gives them.
   *
   * @throws TypeError when the value is not a matrix.
   * @throws Error when the handle was disposed.
   */
  toArrays(): number[][];
  /**
   * One field of the value (a column of a table, a field of a record), copied.
   *
   * @throws Error when the handle was disposed.
   */
  field(name: string): BioJsValue;
  /**
   * Some rows of a table or items of a list, copied. **Only the first 100
   * unless `limit` asks for more**; `toRows()` gives every row.
   *
   * @throws Error when the handle was disposed.
   */
  page(options?: BioValuePageOptions): BioJsValue;
  /**
   * Every row of a table as an object, copied.
   *
   * @throws TypeError when the value is not a table.
   * @throws Error when the handle was disposed.
   */
  toRows(): Array<Record<string, BioJsValue>>;
  /**
   * One whole column of a table, copied.
   *
   * @throws TypeError when the value is not a table.
   * @throws Error when the table has no such column, or the handle was disposed.
   */
  column(name: string): BioJsValue[];
  /** The rows of a table as objects, or the items of a list, a part at a time. */
  [Symbol.iterator](): Iterator<any>;
  /**
   * The numbers of a numeric list or a matrix (row by row), copied.
   *
   * @throws Error when the handle was disposed.
   */
  toFloat64Array(): Float64Array;
  /**
   * Lets the session free the value.
   *
   * @returns Whether the session still held it; false when disposed before.
   */
  dispose(): boolean;
}

/**
 * Turns the tagged form the WebAssembly module returns into JavaScript
 * values; a session does this for you. `host` is the part of a session a
 * handle needs, which only a session has.
 */
export function decodeBioValue(value: unknown, host?: unknown): BioJsValue;
/**
 * Turns JavaScript values into the tagged form the WebAssembly module takes;
 * a session does this for you.
 *
 * @throws TypeError for a value BioLang has no type for: a function, a symbol,
 * a class instance, a cyclic value, a number that is not finite, or a Uint8Array.
 */
export function encodeBioValue(value: unknown): unknown;
