import type { DataPreview } from "./types";

export type ViewerKind = "editor" | "data" | "notebook" | "workflow";

export interface ViewerRegistration {
  id: string;
  kind: ViewerKind;
  extensions: string[];
}

export const viewerRegistry: ViewerRegistration[] = [
  {
    id: "notebook",
    kind: "notebook",
    extensions: ["bln", "bl.md"],
  },
  {
    id: "workflow",
    kind: "workflow",
    extensions: ["blflow"],
  },
  {
    id: "biological-data",
    kind: "data",
    extensions: [
      "fasta", "fa", "fna", "faa", "fastq", "fq", "vcf", "bed", "gff", "gff3",
      "gtf", "sam", "nwk", "newick", "tree", "pdb", "ent", "cif", "mmcif",
      "csv", "tsv", "png", "jpg", "jpeg", "gif", "webp", "svg", "pdf",
    ],
  },
];

function matchesExtension(path: string, extension: string) {
  return path.toLowerCase().endsWith(`.${extension}`);
}

export function viewerForPath(path: string, size = 0): ViewerKind {
  for (const registration of viewerRegistry) {
    if (registration.extensions.some((extension) => matchesExtension(path, extension))) {
      return registration.kind;
    }
  }
  if (path.toLowerCase().endsWith(".json") && size > 512_000) return "data";
  return "editor";
}

export function previewExportFormats(preview: DataPreview) {
  if (preview.kind === "fasta") return ["fasta", "json"];
  if (preview.kind === "newick") return ["newick", "json"];
  if (preview.columns.length) return ["csv", "tsv", "json"];
  return ["json"];
}

/**
 * Files BioLang reads but no viewer shows as text: compressed or binary
 * formats and their indexes. The browser workspace keeps these as the File
 * itself rather than as text, and BioLang reads them a piece at a time.
 */
const binaryDataExtensions = ["bam", "cram", "bai", "crai", "csi", "tbi", "bcf", "gz", "bgz"];

export function isBinaryDataPath(path: string) {
  return binaryDataExtensions.some((extension) => matchesExtension(path, extension));
}

const binaryDescriptions: Array<[string, string, string | undefined]> = [
  [".bam", "BAM alignments", "read_bam"],
  [".cram", "CRAM alignments", "read_cram"],
  [".bai", "BAM index", undefined],
  [".crai", "CRAM index", undefined],
  [".csi", "Coordinate index", undefined],
  [".tbi", "Tabix index", undefined],
  [".bcf", "BCF variants", "read_vcf"],
  [".vcf.gz", "Compressed VCF variants", "read_vcf"],
  [".vcf.bgz", "Compressed VCF variants", "read_vcf"],
  [".fastq.gz", "Compressed FASTQ reads", "read_fastq"],
  [".fq.gz", "Compressed FASTQ reads", "read_fastq"],
  [".fasta.gz", "Compressed FASTA sequences", "read_fasta"],
  [".fa.gz", "Compressed FASTA sequences", "read_fasta"],
  [".bed.gz", "Compressed BED intervals", "read_bed"],
  [".gff.gz", "Compressed GFF features", "read_gff"],
  [".gff3.gz", "Compressed GFF features", "read_gff"],
  [".gtf.gz", "Compressed GTF features", "read_gtf"],
];

function sizeText(bytes: number) {
  if (bytes < 1024) return `${bytes} bytes`;
  const units = ["KB", "MB", "GB", "TB"];
  let value = bytes / 1024;
  let unit = 0;
  while (value >= 1024 && unit < units.length - 1) {
    value /= 1024;
    unit += 1;
  }
  return `${value.toFixed(value < 10 ? 1 : 0)} ${units[unit]}`;
}

/**
 * Where BioLang looks for the index of a BAM, CRAM, or compressed VCF, as
 * workspace paths; empty for files that have no index.
 */
export function indexCandidates(path: string): string[] {
  const lower = path.toLowerCase();
  if (lower.endsWith(".bam")) return [`${path}.bai`, `${path}.csi`, `${path.slice(0, -4)}.bai`];
  if (lower.endsWith(".cram")) return [`${path}.crai`];
  if (lower.endsWith(".vcf.gz") || lower.endsWith(".vcf.bgz") || lower.endsWith(".bcf")) {
    return [`${path}.tbi`, `${path}.csi`];
  }
  return [];
}

/** What a binary file is and how BioLang reads it, in place of its text. */
export function binaryPreview(path: string, size: number): DataPreview {
  const lower = path.toLowerCase();
  const match = binaryDescriptions.find(([suffix]) => lower.endsWith(suffix));
  const description = match?.[1] ?? "Compressed file";
  const reader = match?.[2];
  const summary = [`${description}, ${sizeText(size)}`];
  summary.push(reader
    ? `BioLang reads it with ${reader}("${path}"); it is not shown as text.`
    : "BioLang finds it beside the file it indexes; it is not shown as text.");
  const extension = lower.split(".").pop() ?? "";
  return {
    kind: "text",
    columns: [],
    rows: [],
    summary,
    truncated: false,
    totalBytes: size,
    provenance: { path, format: extension, size },
  };
}
