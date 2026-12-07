import { BioLangSession, type BioLangSource, type RunResult } from "./session.js";

export * from "./session.js";
export * from "./somer.js";
export * from "./values.js";

export interface BioLangOptions {
  fetchSync?: (url: string) => string;
  /** Synchronous reader for binary files (.sav, .dta, .xlsx, .pzfx) not handed over with registerFile. */
  fetchBytesSync?: (url: string) => Uint8Array | string;
}

export class BioLang extends BioLangSession {
  static create(options?: BioLangOptions): Promise<BioLang>;
}

export function run(source: BioLangSource, options?: BioLangOptions): Promise<RunResult>;
export const version: string;
