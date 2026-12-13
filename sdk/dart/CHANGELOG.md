# Changelog

The engine's full release notes are in BioLang's
[CHANGELOG](https://github.com/oriclabs/biolang/blob/main/CHANGELOG.md).
This package's version is the engine version it runs.

## 1.9.1

- Runs engine 1.9.1. Damaged files are errors instead of shorter results,
  missing values are no longer taken for 0, and work that does not fit in memory
  gives an error instead of ending the app. The engine's changelog lists the
  earlier results to check.
- `releaseAll(batch)` frees the handles of a batch in one call.

## 1.9.0

- First release on pub.dev.
- Runs BioLang code and calls its builtins with Dart values, through BioLang's
  C library, engine 1.9.0.
- The build hook bundles the library for Windows, Linux, macOS, Android and iOS:
  downloaded from the matching GitHub release and checked against its SHA-256,
  from a `prebuilt` path you give it, or built from a BioLang checkout.
  `prebuilt` can name a library per target with `{target}` (the Rust target
  triple) or `{abi}` (the Android ABI), and a library for another
  architecture than the target's is refused.
  On iOS, the example app has run on the simulator, not yet on a device.
