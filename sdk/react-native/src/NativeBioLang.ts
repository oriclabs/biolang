// The native module's spec, read by React Native's codegen (package.json
// codegenConfig). It is a C++ TurboModule (cpp/BioLangModule.cpp) that calls
// the BioLang C interface (cpp/biolang.h); values cross as the C library's
// JSON wire text, which src/wire.ts reads and writes. Use src/index.ts.

import { TurboModuleRegistry, type TurboModule } from 'react-native';

export interface Spec extends TurboModule {
  /** The engine's version, such as "1.9.0". */
  version(): string;
  /** The C interface version the library speaks. */
  interfaceVersion(): number;
  /** Opens a session; 0 when it could not be opened. */
  open(): number;
  /** Closes a session: 0, or -1 when there was none. */
  close(session: number): number;
  /** bl_eval: JSON result text. Blocks the JavaScript thread while it runs. */
  evaluate(session: number, source: string): string;
  /** bl_call with a JSON array of wire values. */
  callFunction(session: number, name: string, args: string): string;
  /** bl_get. */
  getVariable(session: number, name: string): string;
  /** bl_set with a wire value. */
  setVariable(session: number, name: string, value: string): string;
  /** bl_register_package with a package bundle's JSON. */
  registerPackage(session: number, bundle: string): string;
  /** bl_eval on a thread of its own; interrupt() stops it. */
  evaluateAsync(session: number, source: string): Promise<string>;
  /** bl_call on a thread of its own; interrupt() stops it. */
  callFunctionAsync(session: number, name: string, args: string): Promise<string>;
  /** bl_session_interrupt: 0, or -1 when there is no session. */
  interrupt(session: number): number;
  /** bl_handle_release: 0, or -1 when there is no such session or handle. */
  releaseHandle(session: number, handle: number): number;
}

export default TurboModuleRegistry.getEnforcing<Spec>('BioLang');
