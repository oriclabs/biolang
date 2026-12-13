# BioLang for React Native

The BioLang bioinformatics engine in React Native apps on iOS and Android:
sequences, statistics, tables and the whole language, running on the
device. It is a C++ TurboModule (New Architecture) over the engine's C
interface, the same library the .NET, Go and Dart packages use.

```ts
import { BioLang, dna } from '@biolang/react-native';

const bl = await BioLang.create();
bl.gcContent(dna('ATGCGC'));                          // 0.666...
bl.reverseComplement(dna('ATGCCA')).data;             // "TGGCAT"
bl.evalValue('import "statistics" as stat\nstat.bonferroni([0.01, 0.02])'); // [0.02, 0.04]
bl.dispose();
```

## Installing

```sh
npm install @biolang/react-native
cd ios && pod install
```

It needs React Native 0.80 or later with the New Architecture (the default
since 0.76), iOS 15.1 or later, and Android 7.0 (API 24) or later.

The engine is not in the npm package (it is tens of megabytes per
platform). The first `pod install` and the first Gradle build download it
from the package version's [GitHub release](https://github.com/oriclabs/biolang/releases),
check each file against the SHA-256 recorded in the package's `native.json`,
and refuse one that does not match. They keep the download in
`~/Library/Caches/BioLang` and Gradle's cache, so it happens once.

- **iOS:** `BioLang.xcframework.zip`, a static library (device arm64;
  simulator arm64 and x86_64) linked into the app with libc++ and
  CoreFoundation. Nothing is loaded at run time, as the App Store wants.
- **Android:** `libbiolang.so` for arm64-v8a, armeabi-v7a and x86_64, packed
  into the APK or bundle. An app that also builds for x86 (32-bit
  emulators) still builds; calls on x86 fail with kind `Unavailable`.

To use libraries of your own instead (a mirror, or a build from source):
`BIOLANG_IOS_XCFRAMEWORK=/path/to/BioLang.xcframework pod install`, and the
Gradle property `biolangJniLibs=/path/to/jniLibs` (a folder of
`<abi>/libbiolang.so`) in the app's `android/gradle.properties`.

### Expo

The module has no config plugin and needs none: in an Expo app with a
development build (`npx expo prebuild`, or EAS Build), autolinking finds it
and the download above runs as usual. It is native code, so it does not run
in Expo Go.

## The API

The same main surface as the [`biolang` npm package](https://www.npmjs.com/package/biolang):

- `BioLang.create(options?)` opens a session; `onOutput` receives what it
  prints (otherwise `console.log` does). `dispose()` closes it.
- `evalValue(source)` runs BioLang and returns the last value; it throws a
  `BioLangError` with `kind` (`NameError`, `TypeError`, `Interrupted`...),
  `message` and `output` when it fails. `run(source)` returns
  `{ ok, value, output, error }` instead of throwing.
- `callValue(name, args)` calls a builtin, or a function the session
  defined, by name. `getValue(name)` and `setValue(name, value)` read and
  define variables.
- **Every builtin is a method**, generated from the engine's builtins with
  its help in the editor: `bl.gcContent(seq)` is
  `bl.callValue('gc_content', [seq])`. Names are camelCase; `to_string` is
  `toStringBuiltin`, as the class has a `toString`. An optional argument
  left `undefined` is not given.
- **Threads:** these run on the JavaScript thread and return when the
  engine does. `evalValueAsync`, `callValueAsync` and `runAsync` run on a
  thread of their own; `interrupt()` stops the running one, which fails with
  kind `Interrupted`, and the session stays usable.
- `version()` is the engine's version.

### Values

Values cross as the C library's JSON wire format and come back as
JavaScript values:

| BioLang | JavaScript |
|---|---|
| Int | `number`, or `bigint` past 2^53 (a `bigint` goes in as an Int) |
| Float | `number` (a whole number goes in as an Int: `float(2)` sends `2.0`) |
| Str, Bool, nil | `string`, `boolean`, `null` |
| List, Tuple | `Array` |
| Record | plain object |
| Map, Set | `Map`, `Set` |
| DNA, RNA, Protein | `BioSequenceValue` (`dna()`, `rna()`, `protein()`) |
| Table | `BioTableValue` (`table(columns, rows)`) |
| Matrix | `BioMatrixValue` |
| anything else (a variant, an interval, a stream...) | `BioOpaqueValue`: its type, text and fields, and a handle, so passed back to the same session it is the value itself; `bl.release(value)` frees it early, and `bl.releaseAll(batch)` all those in a list |

## The example app

`example/` runs a handful of checks when it starts (gc_content, an import,
a DNA result, a 64-bit Int, a table, printing, an error, interrupting an
async call) and shows them. In this repository it takes the engine from
libraries you build or download:

```sh
cd sdk/react-native && npm install && npm run build
cd example && npm install
# Android: a folder of <abi>/libbiolang.so (the release's biolang-c-android/jniLibs)
cd android && ./gradlew assembleRelease -PbiolangJniLibs=/path/to/jniLibs
# iOS: the release's BioLang.xcframework
cd ios && BIOLANG_IOS_XCFRAMEWORK=/path/to/BioLang.xcframework pod install
```

`npm test` in this folder tests the JavaScript layer, and with
`BIOLANG_LIBRARY` set to the C library for your computer it also runs the
conformance cases every BioLang SDK runs (`sdk/conformance/cases.json`)
through it, loading the library with koffi in place of the native module.

**Only run scripts you trust.** A BioLang script can read and write files
and use the network, and there is not yet a way to switch that off for one
session.

https://biolang.dev
