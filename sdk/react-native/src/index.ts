// @biolang/react-native: the BioLang engine in a React Native app, through
// a C++ TurboModule over the engine's C interface (iOS and Android, New
// Architecture).

import NativeBioLang from './NativeBioLang';
import { BioLang as BioLangSession, type BioLangOptions } from './session';

export {
  BioLangError,
  INTERFACE_VERSION,
  type BioLangNative,
  type BioLangOptions,
  type BioLangPackage,
  type PackageBundle,
  type RunResult,
} from './session';
export type { BioLangBuiltins } from './builtins.g';
export type * from './packages.g';
export * from './values';
export { decodeResult, encode, parseJson, type WireResult } from './wire';

/** A BioLang session in this app. Open one with BioLang.create(). */
export class BioLang extends BioLangSession {
  /** Opens a session. */
  static async create(options: BioLangOptions = {}): Promise<BioLang> {
    return new BioLang(NativeBioLang, options);
  }
}

/** The engine's version, such as "1.9.0". */
export function version(): string {
  return NativeBioLang.version();
}

/** Runs BioLang source in a session of its own, and disposes it. */
export async function run(source: string, options: BioLangOptions = {}) {
  const bl = await BioLang.create(options);
  try {
    return await bl.runAsync(source);
  } finally {
    bl.dispose();
  }
}
