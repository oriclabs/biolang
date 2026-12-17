const TYPE_KEY = "__biolangType";
/** The most rows or items the engine copies in one page. */
const MAXIMUM_PAGE = 1_000;

/** A small BioLang table copied into JavaScript. */
export class BioTableValue {
  constructor(columns, rows, meta) {
    this.columns = Object.freeze([...columns]);
    this.rows = rows.map((row) => [...row]);
    // The variable dictionary (labels, missing codes, measures), when the
    // table has one; it goes back to BioLang with the table.
    if (meta !== undefined && meta !== null) {
      Object.defineProperty(this, "meta", { value: meta, enumerable: false, writable: true });
    }
    for (const column of this.columns) {
      if (typeof column === "string" && !(column in this)) {
        Object.defineProperty(this, column, {
          configurable: false,
          enumerable: false,
          get: () => this.column(column),
        });
      }
    }
  }

  get length() { return this.rows.length; }

  *[Symbol.iterator]() {
    yield* this.toRows();
  }

  toRows() {
    return this.rows.map((row) => Object.fromEntries(
      this.columns.map((column, index) => [column, row[index] ?? null]),
    ));
  }

  column(name) {
    const index = this.columns.indexOf(name);
    if (index < 0) throw new Error(`Unknown table column '${name}'`);
    return this.rows.map((row) => row[index] ?? null);
  }
}

/** A small dense row-major matrix copied into JavaScript. */
export class BioMatrixValue {
  constructor({ nrow, ncol, data, rowNames = null, columnNames = null, levels = null }) {
    if (!(data instanceof Float64Array)) throw new TypeError("matrix data must be Float64Array");
    if (data.length !== nrow * ncol) throw new RangeError("matrix shape does not match its data");
    this.nrow = nrow;
    this.ncol = ncol;
    this.data = data;
    this.rowNames = rowNames;
    this.columnNames = columnNames;
    this.levels = levels;
  }

  get shape() { return [this.nrow, this.ncol]; }
  at(row, column) { return this.data[row * this.ncol + column]; }
  row(index) { return this.data.slice(index * this.ncol, (index + 1) * this.ncol); }
  /** The cells, row by row, as a handle of a large matrix gives them. */
  toFloat64Array() { return this.data; }
  /** The rows as arrays of numbers, as a handle of a large matrix gives them. */
  toArrays() { return matrixRows(this.data, this.nrow, this.ncol); }
}

const matrixRows = (data, nrow, ncol) =>
  Array.from({ length: nrow }, (_, i) => Array.from(data.subarray(i * ncol, (i + 1) * ncol)));

/** A DNA, RNA, or protein value with its biological kind preserved. */
export class BioSequenceValue {
  constructor(kind, data) {
    this.kind = kind;
    this.data = data;
  }
  get length() { return this.data.length; }
  toString() { return this.data; }
}

/** A Phred-score vector copied into JavaScript. */
export class BioQualityValue {
  constructor(data) {
    if (!(data instanceof Uint8Array)) throw new TypeError("quality data must be Uint8Array");
    this.data = data;
  }
  get length() { return this.data.length; }
}

/** A compact immutable k-mer copied losslessly from BioLang. */
export class BioKmerValue {
  constructor(data) {
    if (typeof data !== "string" || !/^[ACGT]{1,32}$/.test(data)) {
      throw new TypeError("k-mer data must contain 1 to 32 A/C/G/T bases");
    }
    this.data = data;
  }
  get length() { return this.data.length; }
  toString() { return this.data; }
}

/** A BioLang integer range. */
export class BioRangeValue {
  constructor(start, end, inclusive = false) {
    this.start = start;
    this.end = end;
    this.inclusive = inclusive;
  }
}

/** A genomic interval with coordinate and strand semantics preserved. */
export class BioIntervalValue {
  constructor(chrom, start, end, strand = ".") {
    this.chrom = chrom;
    this.start = start;
    this.end = end;
    this.strand = strand;
  }
}

/** A user-defined BioLang enum value. */
export class BioEnumValue {
  constructor(enumName, variant, fields = []) {
    this.enumName = enumName;
    this.variant = variant;
    this.fields = fields;
  }
}

/** A large or non-copyable value retained by its owning Rust session. */
export class BioValueHandle {
  #host;
  #disposed = false;
  #copied = new Map();

  constructor(descriptor, host) {
    this.session = descriptor.session;
    this.id = descriptor.id;
    this.generation = descriptor.generation;
    this.valueType = descriptor.valueType;
    this.length = descriptor.length ?? null;
    this.rows = descriptor.rows ?? null;
    this.columns = descriptor.columns ?? null;
    this.nonZero = descriptor.nonZero ?? null;
    this.#host = host;
    return new Proxy(this, {
      get(target, property) {
        if (property === "then") return undefined;
        if (typeof property !== "string" || hasValueMember(target, property)) {
          const value = Reflect.get(target, property, target);
          return typeof value === "function" ? value.bind(target) : value;
        }
        return target.field(property);
      },
    });
  }

  get disposed() { return this.#disposed; }
  get shape() { return this.rows == null ? null : [this.rows, this.columns]; }
  // A matrix reads as a small one does; for any other value these read the field of that name.
  get rowNames() { return this.valueType === "Matrix" ? this.#whole("row_names") : this.field("rowNames"); }
  get columnNames() { return this.valueType === "Matrix" ? this.#whole("col_names") : this.field("columnNames"); }

  /**
   * A field copied whole, also when it is so long that it comes as a handle itself. It is copied once and the
   * same array given after, as a small matrix gives its own: `m.rowNames[i]` in a loop stays cheap.
   */
  #whole(name) {
    if (this.#copied.has(name)) return this.#copied.get(name);
    const values = this.field(name);
    let whole = values;
    if (values instanceof BioValueHandle) {
      try {
        whole = values.page({ limit: values.length });
      } finally {
        values.dispose();
      }
    }
    this.#copied.set(name, whole);
    return whole;
  }

  /** The rows of a matrix as arrays of numbers, as `toArrays()` of a small matrix gives. */
  toArrays() {
    this.#assertLive();
    if (this.valueType !== "Matrix") throw new TypeError(`toArrays() needs a Matrix, and this handle holds a ${this.valueType}`);
    return matrixRows(this.toFloat64Array(), this.rows, this.columns);
  }

  /** Read a field from the session-bound value without copying the whole value. */
  field(name) {
    this.#assertLive();
    return this.#host.decode(this.#host.field(this, name));
  }

  /** Rows or items from `offset`: 100 unless `limit` says how many. */
  page(options = {}) {
    this.#assertLive();
    const offset = options.offset ?? 0;
    const limit = options.limit ?? 100;
    // The engine copies at most 1,000 at a time, so a larger page is joined.
    const pages = [this.#read(offset, limit)];
    for (let read = MAXIMUM_PAGE; read < limit; read += MAXIMUM_PAGE) {
      if (pageSize(pages[pages.length - 1]) < MAXIMUM_PAGE) break;
      pages.push(this.#read(offset + read, limit - read));
    }
    return pages.length === 1 ? pages[0] : joinPages(pages);
  }

  /** Every row of a table as an object, as `toRows()` of a small table gives. */
  toRows() { return [...this.#tableRows("toRows")]; }

  /** One whole column of a table, as `column()` of a small table gives. */
  column(name) {
    this.#requireTable("column");
    const values = this.field(name);
    if (!(values instanceof BioValueHandle)) return values;
    try {
      return values.page({ limit: values.length });
    } finally {
      values.dispose();
    }
  }

  /** The rows of a table, or the items of a list, copied a part at a time. */
  *[Symbol.iterator]() {
    if (this.valueType === "Table") {
      yield* this.#tableRows("iteration");
      return;
    }
    if (this.valueType !== "List") {
      throw new TypeError(`A ${this.valueType} handle cannot be iterated`);
    }
    for (let offset = 0; offset < this.length; offset += MAXIMUM_PAGE) {
      yield* this.page({ offset, limit: MAXIMUM_PAGE });
    }
  }

  #read(offset, limit) {
    return this.#host.decode(
      this.#host.page(this.id, this.generation, offset, Math.min(limit, MAXIMUM_PAGE)),
    );
  }

  #requireTable(method) {
    this.#assertLive();
    if (this.valueType !== "Table") {
      throw new TypeError(`${method}() needs a Table, and this handle holds a ${this.valueType}`);
    }
  }

  *#tableRows(method) {
    this.#requireTable(method);
    // Fewer rows at a time when there are many columns, to keep a part small.
    const limit = Math.max(1, Math.min(MAXIMUM_PAGE, Math.floor(1_000_000 / (this.columns || 1))));
    for (let offset = 0; offset < this.rows; offset += limit) {
      yield* this.page({ offset, limit }).toRows();
    }
  }

  toFloat64Array() {
    this.#assertLive();
    return this.#host.float64(this.id, this.generation);
  }

  dispose() {
    if (this.#disposed) return false;
    this.#disposed = true;
    return this.#host.release(this.id, this.generation);
  }

  _descriptor() {
    this.#assertLive();
    return {
      [TYPE_KEY]: "handle",
      session: this.session,
      id: this.id,
      generation: this.generation,
    };
  }

  #assertLive() {
    if (this.#disposed) throw new Error("BioLang value handle has been disposed");
  }
}

/** Decode the tagged objects emitted directly by the Rust/WASM boundary. */
export function decodeBioValue(value, host = null) {
  if (value === null || value === undefined || typeof value !== "object") return value;
  if (Array.isArray(value)) return value.map((item) => decodeBioValue(item, host));
  if (ArrayBuffer.isView(value)) return value;

  switch (value[TYPE_KEY]) {
    case "int64": return BigInt(value.value);
    case "table": return new BioTableValue(
      value.columns,
      value.rows.map((row) => row.map((item) => decodeBioValue(item, host))),
      value.meta === undefined ? undefined : decodeBioValue(value.meta, host),
    );
    case "matrix": return new BioMatrixValue({
      nrow: value.nrow,
      ncol: value.ncol,
      data: value.data,
      rowNames: value.rowNames ?? null,
      columnNames: value.columnNames ?? null,
      levels: value.levels ? Object.fromEntries(value.levels) : null,
    });
    case "sequence": return new BioSequenceValue(value.sequenceKind, value.data);
    case "quality": return new BioQualityValue(value.data);
    case "kmer": return new BioKmerValue(value.data);
    case "record": {
      const result = Object.create(null);
      for (const [key, item] of Object.entries(value.entries)) {
        result[key] = decodeBioValue(item, host);
      }
      return result;
    }
    case "map": return new Map(Object.entries(value.entries).map(
      ([key, item]) => [key, decodeBioValue(item, host)],
    ));
    case "set": return new Set(value.values.map((item) => decodeBioValue(item, host)));
    case "tuple": return Object.freeze(value.values.map((item) => decodeBioValue(item, host)));
    case "range": return new BioRangeValue(
      decodeBioValue(value.start, host), decodeBioValue(value.end, host), value.inclusive,
    );
    case "interval": return new BioIntervalValue(
      value.chrom, decodeBioValue(value.start, host),
      decodeBioValue(value.end, host), value.strand,
    );
    case "enum": return new BioEnumValue(
      value.enumName, value.variant,
      value.fields.map((item) => decodeBioValue(item, host)),
    );
    case "regex": return new RegExp(value.pattern, value.flags);
    case "handle": {
      if (!host) throw new Error("A BioLang handle requires its owning session");
      return new BioValueHandle(value, host);
    }
    default: {
      if (Object.hasOwn(value, TYPE_KEY)) {
        throw new TypeError(`Unsupported BioLang value tag '${value[TYPE_KEY]}'`);
      }
      const result = Object.create(null);
      for (const [key, item] of Object.entries(value)) {
        result[key] = decodeBioValue(item, host);
      }
      return result;
    }
  }
}

/** Convert supported JavaScript data into the explicit WASM interop schema. */
export function encodeBioValue(value, seen = new WeakSet()) {
  if (value === null || value === undefined) return null;
  // NaN, the infinities and -0 are BioLang Floats, as in the other SDKs;
  // the engine decides Int or Float (see bl-wasm's js_number).
  if (typeof value === "number") return value;
  if (["string", "boolean"].includes(typeof value)) return value;
  if (typeof value === "bigint") return { [TYPE_KEY]: "int64", value: value.toString() };
  if (typeof value === "function" || typeof value === "symbol") {
    throw new TypeError(`Cannot marshal JavaScript ${typeof value} as a BioLang value`);
  }
  if (typeof value !== "object") throw new TypeError("Unsupported JavaScript value");
  if (seen.has(value)) throw new TypeError("Cannot marshal a cyclic JavaScript value");

  if (value instanceof BioValueHandle) return value._descriptor();
  if (value instanceof BioSequenceValue) {
    return { [TYPE_KEY]: "sequence", sequenceKind: value.kind, data: value.data };
  }
  if (value instanceof BioQualityValue) {
    return { [TYPE_KEY]: "quality", data: value.data };
  }
  if (value instanceof BioKmerValue) {
    return { [TYPE_KEY]: "kmer", data: value.data };
  }
  if (value instanceof BioRangeValue) {
    return {
      [TYPE_KEY]: "range", start: encodeBioValue(value.start, seen),
      end: encodeBioValue(value.end, seen), inclusive: value.inclusive,
    };
  }
  if (value instanceof BioIntervalValue) {
    return {
      [TYPE_KEY]: "interval", chrom: value.chrom,
      start: encodeBioValue(value.start, seen), end: encodeBioValue(value.end, seen),
      strand: value.strand,
    };
  }
  if (value instanceof BioEnumValue) {
    seen.add(value);
    const fields = value.fields.map((item) => encodeBioValue(item, seen));
    seen.delete(value);
    return {
      [TYPE_KEY]: "enum", enumName: value.enumName, variant: value.variant, fields,
    };
  }
  if (value instanceof BioTableValue) {
    seen.add(value);
    const encoded = {
      [TYPE_KEY]: "table",
      columns: [...value.columns],
      rows: value.rows.map((row) => row.map((item) => encodeBioValue(item, seen))),
    };
    if (value.meta !== undefined) encoded.meta = encodeBioValue(value.meta, seen);
    seen.delete(value);
    return encoded;
  }
  if (value instanceof BioMatrixValue) {
    return {
      [TYPE_KEY]: "matrix", nrow: value.nrow, ncol: value.ncol,
      data: value.data, rowNames: value.rowNames, columnNames: value.columnNames,
      levels: value.levels && Object.entries(value.levels),
    };
  }
  if (value instanceof Uint8Array) {
    throw new TypeError(
      "Uint8Array has no unambiguous BioLang type; wrap Phred scores in BioQualityValue or pass Array.from(value)",
    );
  }
  if (value instanceof Float64Array) {
    return Array.from(value, item => encodeBioValue(item, seen));
  }
  if (value instanceof RegExp) {
    return { [TYPE_KEY]: "regex", pattern: value.source, flags: value.flags };
  }
  if (value instanceof Map) {
    seen.add(value);
    const entries = Object.create(null);
    for (const [key, item] of value) {
      if (typeof key !== "string") throw new TypeError("BioLang Map keys must be strings");
      entries[key] = encodeBioValue(item, seen);
    }
    seen.delete(value);
    return { [TYPE_KEY]: "map", entries };
  }
  if (value instanceof Set) {
    seen.add(value);
    const values = [...value].map((item) => encodeBioValue(item, seen));
    seen.delete(value);
    return { [TYPE_KEY]: "set", values };
  }
  if (Array.isArray(value)) {
    seen.add(value);
    const values = value.map((item) => encodeBioValue(item, seen));
    seen.delete(value);
    return values;
  }
  if (Object.getPrototypeOf(value) !== Object.prototype && Object.getPrototypeOf(value) !== null) {
    throw new TypeError(`Cannot marshal JavaScript ${value.constructor?.name ?? "object"}`);
  }
  seen.add(value);
  const entries = Object.create(null);
  for (const [key, item] of Object.entries(value)) entries[key] = encodeBioValue(item, seen);
  seen.delete(value);
  return { [TYPE_KEY]: "record", entries };
}

function pageSize(page) {
  if (page instanceof BioTableValue) return page.rows.length;
  if (page instanceof BioMatrixValue) return page.nrow;
  if (page instanceof Map || page instanceof Set) return page.size;
  if (Array.isArray(page)) return page.length;
  return Object.keys(page).length;
}

function joinPages(pages) {
  const [first] = pages;
  if (first instanceof BioTableValue) {
    return new BioTableValue(first.columns, pages.flatMap((page) => page.rows));
  }
  if (first instanceof BioMatrixValue) {
    const nrow = pages.reduce((sum, page) => sum + page.nrow, 0);
    const data = new Float64Array(nrow * first.ncol);
    let filled = 0;
    for (const page of pages) {
      data.set(page.data, filled);
      filled += page.data.length;
    }
    return new BioMatrixValue({
      nrow,
      ncol: first.ncol,
      data,
      rowNames: first.rowNames && pages.flatMap((page) => page.rowNames),
      columnNames: first.columnNames,
    });
  }
  if (first instanceof Map) return new Map(pages.flatMap((page) => [...page]));
  if (first instanceof Set) return new Set(pages.flatMap((page) => [...page]));
  if (Array.isArray(first)) return pages.flat();
  return Object.assign(Object.create(null), ...pages);
}

function hasValueMember(target, property) {
  let owner = target;
  while (owner && owner !== Object.prototype) {
    if (Object.prototype.hasOwnProperty.call(owner, property)) return true;
    owner = Object.getPrototypeOf(owner);
  }
  return false;
}

export function isPromiseLike(value) {
  return value != null && (typeof value === "object" || typeof value === "function")
    && typeof value.then === "function";
}
