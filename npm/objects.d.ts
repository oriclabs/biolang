import { BioExpression, type BioArgument, type BioRow } from "./dsl.js";

/**
 * The conditions of `BioTable.where()`, by column: a value means equal to it,
 * and an object of eq, ne, gt, gte, lt and lte compares. All must hold.
 *
 * ```ts
 * table.where({ chrom: "chr17", depth: { gte: 30 } });
 * ```
 */
export type BioPredicate = Record<string, BioArgument | Partial<Record<"eq" | "ne" | "gt" | "gte" | "lt" | "lte", BioArgument>>>;

/**
 * BioLang code for a table, built up without running; run it with a session
 * or a SOMER executor.
 *
 * ```ts
 * import { tableFromCsv } from "biolang/objects";
 *
 * const deep = tableFromCsv("variants.csv").where({ depth: { gte: 30 } });
 * bl.run(deep.column("depth").mean());
 * ```
 */
export class BioTable extends BioExpression {
  /** The rows for which predicate is true; a function gets each row as an expression. */
  filter(predicate: BioArgument | ((row: BioRow) => BioExpression)): BioTable;
  /**
   * The rows that meet every condition.
   *
   * @throws TypeError for no conditions, or an unknown comparison.
   */
  where(predicate: BioPredicate): BioTable;
  /** One column, by name. */
  column(name: string): BioColumn;
  /** Only these columns, in this order. */
  select(...names: string[]): BioTable;
  /** All but these columns. */
  drop(...names: string[]): BioTable;
  /** The first rows; 6 by default. */
  head(count?: number): BioTable;
  /** The rows sorted by these columns. */
  arrange(...names: string[]): BioTable;
  /** How many rows. */
  count(): BioScalar;
  /** A summary of each column. */
  summary(): BioExpression;
}

/** BioLang code for one column of a table, built up without running. */
export class BioColumn extends BioExpression {
  /** The mean. */
  mean(): BioScalar;
  /** The median. */
  median(): BioScalar;
  /** The most common value. */
  mode(): BioScalar;
  /** The smallest value. */
  min(): BioScalar;
  /** The largest value. */
  max(): BioScalar;
  /** The total. */
  sum(): BioScalar;
  /** The sample variance. */
  variance(): BioScalar;
  /** The sample standard deviation. */
  stdev(): BioScalar;
  /** The quantile at a probability from 0 to 1. */
  quantile(probability: number): BioScalar;
  /** A histogram plot, with the options of the histogram builtin. */
  histogram(options?: Record<string, BioArgument>): BioPlot;
  /** A density plot, with the options of the density_plot builtin. */
  density(options?: Record<string, BioArgument>): BioPlot;
  /** A box plot, with the options of the boxplot builtin. */
  boxplot(options?: Record<string, BioArgument>): BioPlot;
}

/** BioLang code for a single value, built up without running. */
export class BioScalar extends BioExpression {}
/** BioLang code for a plot, built up without running. Showing the plot is up to the host. */
export class BioPlot extends BioExpression {}

/** BioLang code for a DNA, RNA or protein sequence, built up without running. */
export class BioSequence extends BioExpression {
  /** The fraction of G and C. */
  gcContent(): BioScalar;
  /** The reverse complement. */
  reverseComplement(): BioSequence;
  /** DNA transcribed to RNA. */
  transcribe(): BioSequence;
  /** Translated to protein. */
  translate(): BioSequence;
  /** How many letters. */
  length(): BioScalar;
}

/** BioLang code for a matrix, built up without running. */
export class BioMatrix extends BioExpression {
  /** The transpose. */
  transpose(): BioMatrix;
  /** A principal component analysis, with the options of the pca builtin. */
  pca(options?: Record<string, BioArgument>): BioExpression;
  /** A heatmap plot, with the options of the heatmap builtin. */
  heatmap(options?: Record<string, BioArgument>): BioPlot;
}

/** A table read from a CSV file by read_csv when the code runs; options are those of read_csv. */
export function tableFromCsv(path: string, options?: Record<string, BioArgument>): BioTable;
/** A table made from a list of rows (objects) by the table builtin when the code runs. */
export function tableValue(rows: BioArgument[]): BioTable;
/**
 * A sequence of letters, DNA by default.
 *
 * @throws TypeError for a kind other than dna, rna or protein.
 */
export function sequenceValue(value: string, kind?: "dna" | "rna" | "protein"): BioSequence;
/** A matrix made from a list of rows by the matrix builtin when the code runs. */
export function matrixValue(value: BioArgument): BioMatrix;
