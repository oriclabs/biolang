# Changelog

The engine's full release notes are in BioLang's
[CHANGELOG](https://github.com/oriclabs/biolang/blob/main/CHANGELOG.md).
This package's version is the engine version it runs.

## 1.9.0

- First release on pub.dev.
- Runs BioLang code and calls its builtins with Dart values, through BioLang's
  C library, engine 1.9.0.
- The build hook bundles the library for Windows, Linux, macOS and Android:
  downloaded from the matching GitHub release and checked against its SHA-256,
  from a `prebuilt` path you give it, or built from a BioLang checkout.
  iOS builds from a checkout.
