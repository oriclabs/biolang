// The library the build hook (hook/build.dart) builds and bundles with the
// app, reached through @Native so that Dart and Flutter find it wherever
// they put it on each platform (an APK's lib folder, an iOS framework...).

@DefaultAsset('package:biolang/biolang.dart')
library;

import 'dart:ffi';

import 'package:ffi/ffi.dart';

@Native<Uint64 Function()>(symbol: 'bl_session_open')
external int blSessionOpen();

@Native<Int32 Function(Uint64)>(symbol: 'bl_session_close')
external int blSessionClose(int session);

@Native<Int32 Function(Uint64)>(symbol: 'bl_session_interrupt')
external int blSessionInterrupt(int session);

@Native<Pointer<Utf8> Function(Uint64, Pointer<Utf8>)>(symbol: 'bl_eval')
external Pointer<Utf8> blEval(int session, Pointer<Utf8> source);

@Native<Pointer<Utf8> Function(Uint64, Pointer<Utf8>)>(symbol: 'bl_get')
external Pointer<Utf8> blGet(int session, Pointer<Utf8> name);

@Native<Pointer<Utf8> Function(Uint64, Pointer<Utf8>, Pointer<Utf8>)>(
  symbol: 'bl_call',
)
external Pointer<Utf8> blCall(
  int session,
  Pointer<Utf8> function,
  Pointer<Utf8> arguments,
);

@Native<Pointer<Utf8> Function(Uint64, Pointer<Utf8>, Pointer<Utf8>)>(
  symbol: 'bl_set',
)
external Pointer<Utf8> blSet(
  int session,
  Pointer<Utf8> name,
  Pointer<Utf8> value,
);

@Native<Void Function(Pointer<Utf8>)>(symbol: 'bl_string_free')
external void blStringFree(Pointer<Utf8> text);

@Native<Pointer<Utf8> Function()>(symbol: 'bl_version')
external Pointer<Utf8> blVersion();

@Native<Uint32 Function()>(symbol: 'bl_interface_version')
external int blInterfaceVersion();

@Native<Int32 Function(Uint64, Uint64)>(symbol: 'bl_handle_release')
external int blHandleRelease(int session, int handle);

@Native<Pointer<Utf8> Function(Uint64, Pointer<Utf8>)>(
  symbol: 'bl_register_package',
)
external Pointer<Utf8> blRegisterPackage(int session, Pointer<Utf8> bundle);
