import { BioLangSession, type BioLangSource, type RunResult } from "./session.js";

export * from "./session.js";
export * from "./somer.js";
export * from "./values.js";

export interface BioLangOptions {
  cwd?: string;
  network?: boolean;
  /** Receives what BioLang prints during evalValue, callValue and direct calls; run() returns its output instead. */
  onOutput?: (text: string) => void;
}

export class BioLang extends BioLangSession {
  static create(options?: BioLangOptions): Promise<BioLang>;
}

export function run(source: BioLangSource, options?: BioLangOptions): Promise<RunResult>;
export const version: string;
