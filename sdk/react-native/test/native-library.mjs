// A stand-in for the TurboModule in Node: the same spec (src/NativeBioLang.ts)
// over the BioLang C library, loaded with koffi, so the JavaScript layer can
// be tested against the real engine. The async calls run on koffi's worker
// threads, as the module runs them on threads of its own.
//
// BIOLANG_LIBRARY names the library (biolang.dll, libbiolang.so or
// libbiolang.dylib); without it, or without koffi, the engine tests skip.

import { existsSync } from 'node:fs';
import { createRequire } from 'node:module';

const require = createRequire(import.meta.url);

export function loadNative() {
  const path = process.env.BIOLANG_LIBRARY;
  if (!path || !existsSync(path)) return { native: null, why: 'set BIOLANG_LIBRARY to the C library to run these' };
  let koffi;
  try {
    koffi = require('koffi');
  } catch {
    return { native: null, why: 'koffi is not installed' };
  }
  const lib = koffi.load(path);
  const fn = (signature) => lib.func(signature);
  const version = fn('const char *bl_version()');
  const interfaceVersion = fn('uint32_t bl_interface_version()');
  const open = fn('uint64_t bl_session_open()');
  const close = fn('int32_t bl_session_close(uint64_t)');
  const interrupt = fn('int32_t bl_session_interrupt(uint64_t)');
  const release = fn('int32_t bl_handle_release(uint64_t, uint64_t)');
  const evalRaw = fn('void *bl_eval(uint64_t, const char *)');
  const callRaw = fn('void *bl_call(uint64_t, const char *, const char *)');
  const getRaw = fn('void *bl_get(uint64_t, const char *)');
  const setRaw = fn('void *bl_set(uint64_t, const char *, const char *)');
  const registerRaw = fn('void *bl_register_package(uint64_t, const char *)');
  const free = fn('void bl_string_free(void *)');
  const take = (pointer) => {
    const text = koffi.decode(pointer, 'char', -1);
    free(pointer);
    return text;
  };
  const later = (raw, ...args) =>
    new Promise((resolve, reject) => {
      raw.async(...args, (error, pointer) => (error ? reject(error) : resolve(take(pointer))));
    });
  const id = (session) => BigInt(session);
  return {
    native: {
      version: () => version(),
      interfaceVersion: () => interfaceVersion(),
      open: () => Number(open()),
      close: (s) => close(id(s)),
      evaluate: (s, source) => take(evalRaw(id(s), source)),
      callFunction: (s, name, args) => take(callRaw(id(s), name, args)),
      getVariable: (s, name) => take(getRaw(id(s), name)),
      setVariable: (s, name, value) => take(setRaw(id(s), name, value)),
      registerPackage: (s, bundle) => take(registerRaw(id(s), bundle)),
      evaluateAsync: (s, source) => later(evalRaw, id(s), source),
      callFunctionAsync: (s, name, args) => later(callRaw, id(s), name, args),
      interrupt: (s) => interrupt(id(s)),
      releaseHandle: (s, handle) => release(id(s), BigInt(handle)),
    },
    why: null,
  };
}
