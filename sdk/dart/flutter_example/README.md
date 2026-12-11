# BioLang in a Flutter app

Type BioLang code, run it off the UI isolate with `evalAsync`, and stop it
with `interrupt()`. The `biolang` package's build hook compiles the engine
for the device and bundles it; `pubspec.yaml` asks for its debug profile,
which compiles much faster (remove that for a release build).

```sh
flutter run -d <device>
flutter test integration_test -d <device>
```

Needs Rust with the device's target, for example
`rustup target add x86_64-linux-android aarch64-linux-android` (or
`aarch64-apple-ios-sim` for the iOS simulator), as the example sits in the
source tree and builds the engine. An app that installs `biolang` from
pub.dev needs no Rust: the hook downloads the release's library, iOS
included. (`from_source: false` under `hooks: user_defines: biolang:` does
that here too, once `hook/prebuilt.json` lists a release.)
