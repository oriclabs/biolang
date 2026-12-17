// The C interface (crates/bl-ffi/include/biolang.h) through dart:ffi. Only
// this file touches native memory: every string the library returns is
// copied and freed in `_take`, and every string passed in is freed after
// the call.

import 'dart:convert';
import 'dart:ffi';
import 'dart:io' show stdout;
import 'dart:isolate';

import 'package:ffi/ffi.dart';

import 'bundled.dart' as bundled;
import 'values.dart';

typedef _OpenC = Uint64 Function();
typedef _OpenD = int Function();
typedef _SessionC = Int32 Function(Uint64);
typedef _SessionD = int Function(int);
typedef _OneTextC = Pointer<Utf8> Function(Uint64, Pointer<Utf8>);
typedef _OneTextD = Pointer<Utf8> Function(int, Pointer<Utf8>);
typedef _TwoTextC =
    Pointer<Utf8> Function(Uint64, Pointer<Utf8>, Pointer<Utf8>);
typedef _TwoTextD = Pointer<Utf8> Function(int, Pointer<Utf8>, Pointer<Utf8>);
typedef _FreeC = Void Function(Pointer<Utf8>);
typedef _FreeD = void Function(Pointer<Utf8>);
typedef _VersionC = Pointer<Utf8> Function();
typedef _VersionD = Pointer<Utf8> Function();
typedef _InterfaceC = Uint32 Function();
typedef _InterfaceD = int Function();
typedef _ReleaseC = Int32 Function(Uint64, Uint64);
typedef _ReleaseD = int Function(int, int);

/// The BioLang library: open it once, then open sessions from it.
class BioLang {
  BioLang._fromLibrary(this.path, DynamicLibrary library)
    : _open = library.lookupFunction<_OpenC, _OpenD>('bl_session_open'),
      _close = library.lookupFunction<_SessionC, _SessionD>('bl_session_close'),
      _interrupt = library.lookupFunction<_SessionC, _SessionD>(
        'bl_session_interrupt',
      ),
      _eval = library.lookupFunction<_OneTextC, _OneTextD>('bl_eval'),
      _get = library.lookupFunction<_OneTextC, _OneTextD>('bl_get'),
      _call = library.lookupFunction<_TwoTextC, _TwoTextD>('bl_call'),
      _set = library.lookupFunction<_TwoTextC, _TwoTextD>('bl_set'),
      _free = library.lookupFunction<_FreeC, _FreeD>('bl_string_free'),
      _version = library.lookupFunction<_VersionC, _VersionD>('bl_version'),
      _interfaceVersion = library.lookupFunction<_InterfaceC, _InterfaceD>(
        'bl_interface_version',
      ),
      // A library from before handles has none, and sends none out.
      _release = library.providesSymbol('bl_handle_release')
          ? library.lookupFunction<_ReleaseC, _ReleaseD>('bl_handle_release')
          : null,
      // A library from before 1.10 has no package bundles.
      _registerPackage = library.providesSymbol('bl_register_package')
          ? library.lookupFunction<_OneTextC, _OneTextD>('bl_register_package')
          : null;

  BioLang._bundled()
    : path = null,
      _open = bundled.blSessionOpen,
      _close = bundled.blSessionClose,
      _interrupt = bundled.blSessionInterrupt,
      _eval = bundled.blEval,
      _get = bundled.blGet,
      _call = bundled.blCall,
      _set = bundled.blSet,
      _free = bundled.blStringFree,
      _version = bundled.blVersion,
      _interfaceVersion = bundled.blInterfaceVersion,
      _release = bundled.blHandleRelease,
      _registerPackage = bundled.blRegisterPackage;

  /// Opens the library the package's build hook built and bundled with the
  /// program or app, or, given a [path], the library at that path.
  factory BioLang.open([String? path]) {
    final opened = path == null
        ? BioLang._bundled()
        : BioLang._fromLibrary(path, DynamicLibrary.open(path));
    if (opened.interfaceVersion != interfaceVersionSpoken) {
      throw StateError(
        'the library speaks interface ${opened.interfaceVersion}; this package speaks $interfaceVersionSpoken',
      );
    }
    return opened;
  }

  /// The C interface version this package speaks.
  static const interfaceVersionSpoken = 1;

  /// Where the library was loaded from; null for the bundled one.
  final String? path;

  final _OpenD _open;
  final _SessionD _close;
  final _SessionD _interrupt;
  final _OneTextD _eval;
  final _OneTextD _get;
  final _TwoTextD _call;
  final _TwoTextD _set;
  final _FreeD _free;
  final _VersionD _version;
  final _InterfaceD _interfaceVersion;
  final _ReleaseD? _release;
  final _OneTextD? _registerPackage;

  /// The engine's version.
  String get version => _version().toDartString();

  /// The C interface version the loaded library speaks.
  /// [BioLang.open] refuses a library whose version is not
  /// [interfaceVersionSpoken].
  int get interfaceVersion => _interfaceVersion();

  /// Opens a session. What it prints goes to [onOutput] after each call,
  /// by default to stdout.
  Session session({void Function(String text)? onOutput}) {
    final id = _open();
    if (id == 0)
      throw StateError('the BioLang engine could not open a session');
    return Session._(this, id, onOutput ?? stdout.write);
  }

  String _take(Pointer<Utf8> result) {
    if (result == nullptr)
      throw StateError('the BioLang library returned no result');
    try {
      return result.toDartString();
    } on OutOfMemoryError {
      throw BioLangException(
        'MemoryError',
        'the result is larger than Dart can hold, or than the memory left; '
            'take the part of it you need',
      );
    } finally {
      _free(result);
    }
  }

  String _withText(String text, Pointer<Utf8> Function(Pointer<Utf8>) body) {
    final native = text.toNativeUtf8();
    try {
      return _take(body(native));
    } finally {
      malloc.free(native);
    }
  }

  String _withTexts(
    String a,
    String b,
    Pointer<Utf8> Function(Pointer<Utf8>, Pointer<Utf8>) body,
  ) {
    final first = a.toNativeUtf8();
    final second = b.toNativeUtf8();
    try {
      return _take(body(first, second));
    } finally {
      malloc.free(first);
      malloc.free(second);
    }
  }

  String _evalRaw(int id, String source) =>
      _withText(source, (s) => _eval(id, s));
}

/// A BioLang session: variables and functions persist from call to call.
///
/// A session is a number the library looks up, not a pointer, so it can be
/// used from any isolate: [evalAsync] runs a call on a background isolate,
/// and [interrupt] stops it from this one. Calls to one session take turns.
/// [close] it when done. A session that is never closed is closed when the
/// garbage collector frees it, but that can be much later.
class Session {
  Session._(this._bioLang, this._id, this._onOutput) {
    _finalizer.attach(this, (_bioLang._close, _id), detach: this);
  }

  // Closes a session dropped without close() once the collector frees it.
  // Static, as a finalizer that is itself collected never runs, and holding
  // only the close function and the id, as anything holding the session
  // would keep it alive.
  static final Finalizer<(_SessionD, int)> _finalizer = Finalizer(
    (session) => session.$1(session.$2),
  );

  final BioLang _bioLang;
  final int _id;
  final void Function(String) _onOutput;
  bool _closed = false;

  int get _open {
    if (_closed)
      throw BioLangException('SessionError', 'the session is closed');
    return _id;
  }

  /// Runs BioLang source and returns the value of its last expression.
  Object? eval(String source) =>
      _result(_bioLang._evalRaw(_open, _text(source, 'the source')));

  /// Calls a builtin, or a function this session defined, with Dart values.
  Object? call(String function, [List<Object?> arguments = const []]) {
    _text(function, 'the function name');
    final encoded = _encode(arguments);
    final id = _open;
    return _result(
      _bioLang._withTexts(
        function,
        encoded,
        (f, a) => _bioLang._call(id, f, a),
      ),
    );
  }

  // The packages this session has imported, each under a private name
  // (__bl_apis) that keeps the session's own variables apart.
  final Set<String> _importedPackages = <String>{};

  static final _packageName = RegExp(r'^[a-z][a-z0-9_-]{0,63}$');

  /// A BioLang package by name: one installed with `bl install`, one in
  /// `./packages`, a bundled one (`apis`), or one registered with
  /// [registerPackage]. It is imported the first time one of its functions
  /// is called: `session.use('pgx').call('star', [calls])`.
  BioLangPackage use(String name) {
    if (!_packageName.hasMatch(name)) {
      throw ArgumentError.value(
        name,
        'name',
        "not a package name: lowercase letters, digits, '_' and '-', starting with a letter",
      );
    }
    return BioLangPackage._(this, name);
  }

  /// Registers a package bundle: a whole package as JSON (text, or a map
  /// `jsonEncode` can write) with its name, version, the BioLang it needs,
  /// the capabilities it declares and its modules' sources. [use] and
  /// `import` then find it by name, and its code runs with only the
  /// capabilities it declares. Registering the same name again replaces it.
  /// Returns the package's name; throws a [BioLangException] of kind
  /// `PackageError` for a bundle that is not valid or needs a newer BioLang.
  String registerPackage(Object bundle) {
    final text = bundle is String ? bundle : jsonEncode(bundle);
    final register = _bioLang._registerPackage;
    if (register == null) {
      throw BioLangException(
        'PackageError',
        'this BioLang library is older than package bundles (1.10)',
      );
    }
    final id = _open;
    final name =
        _result(
              _bioLang._withText(
                _text(text, 'the bundle'),
                (b) => register(id, b),
              ),
            )
            as String;
    // Registered again, the code is new: import it afresh.
    _importedPackages.remove(name);
    return name;
  }

  /// A session variable.
  Object? operator [](String name) {
    _text(name, 'the variable name');
    final id = _open;
    return _result(_bioLang._withText(name, (n) => _bioLang._get(id, n)));
  }

  /// Defines a session variable from a Dart value.
  void operator []=(String name, Object? value) {
    _text(name, 'the variable name');
    final encoded = _encode(value);
    final id = _open;
    _result(
      _bioLang._withTexts(name, encoded, (n, v) => _bioLang._set(id, n, v)),
    );
  }

  /// Runs [source] on a background isolate, so a long run does not block
  /// this one (in Flutter, the UI). [interrupt] stops it.
  Future<Object?> evalAsync(String source) async {
    _text(source, 'the source');
    final id = _open;
    final path = _bioLang.path;
    final json = await Isolate.run(
      () => BioLang.open(path)._evalRaw(id, source),
    );
    return _result(json);
  }

  /// Lets the session forget a value it sent out as an [Opaque], so its
  /// memory can go before the session closes. Sending that Opaque back
  /// afterwards, or releasing it again, throws a [BioLangException] of kind
  /// `ArgumentError`.
  void release(Opaque value) {
    final id = _open;
    final release = _bioLang._release;
    if (release == null) {
      throw BioLangException(
        'ArgumentError',
        'this BioLang library has no bl_handle_release',
      );
    }
    final handle = value.handle;
    if (handle == null || handle <= 0 || release(id, handle) != 0) {
      throw BioLangException(
        'ArgumentError',
        'no value with handle $handle in this session',
      );
    }
  }

  /// Releases every [Opaque] in [value]: a batch of variants or
  /// reads from `streamTake`, a list, a map or a [BlTable]. Returns how many it released,
  /// and passes over those that were released before.
  int releaseAll(Object? value) {
    final id = _open;
    final release = _bioLang._release;
    if (release == null) {
      throw BioLangException(
        'ArgumentError',
        'this BioLang library has no bl_handle_release',
      );
    }
    var released = 0;
    void walk(Object? value) {
      if (value is Opaque) {
        final handle = value.handle;
        if (handle != null && handle > 0 && release(id, handle) == 0) {
          released++;
        }
      } else if (value is Map) {
        value.values.forEach(walk);
      } else if (value is Iterable) {
        value.forEach(walk);
      } else if (value is BlTuple) {
        value.items.forEach(walk);
      } else if (value is BlTable) {
        value.rows.forEach(walk);
      }
    }

    walk(value);
    return released;
  }

  /// Asks the running call to stop; it throws a [BioLangException] of kind
  /// `Interrupted`, and the session stays usable.
  void interrupt() => _bioLang._interrupt(_open);

  /// Ends the session's engine thread. Closing again does nothing.
  void close() {
    if (!_closed) {
      _closed = true;
      _finalizer.detach(this);
      _bioLang._close(_id);
    }
  }

  /// Whether [close] has been called. A closed session throws a
  /// [BioLangException] of kind `SessionError` from every call.
  bool get isClosed => _closed;

  // UTF-8 has no form for a lone surrogate: toNativeUtf8 would send U+FFFD.
  static String _text(String text, String what) {
    try {
      return Wire.checkText(text, what);
    } on ArgumentError catch (e) {
      throw BioLangException('ArgumentError', '${e.message}');
    }
  }

  String _encode(Object? value) {
    try {
      return Wire.encode(value);
    } on ArgumentError catch (e) {
      throw BioLangException('ArgumentError', '${e.message}');
    }
  }

  Object? _result(String json) {
    final result = (jsonDecode(json) as Map).cast<String, Object?>();
    final output = result['output'] as String? ?? '';
    if (output.isNotEmpty) _onOutput(output);
    if (result['ok'] == true) return Wire.decode(result['value']);
    final error = (result['error'] as Map).cast<String, Object?>();
    throw BioLangException(
      error['kind'] as String,
      error['message'] as String,
      output,
    );
  }
}

/// A BioLang package in a session, from [Session.use].
class BioLangPackage {
  BioLangPackage._(this._session, this.name);

  final Session _session;

  /// The package's name.
  final String name;

  String get _alias => packageAlias(name);

  /// Imports the package into the session, if it has not been yet.
  void load() {
    if (_session._importedPackages.add(name)) {
      try {
        _session.eval('import "$name" as $_alias');
      } catch (_) {
        _session._importedPackages.remove(name);
        rethrow;
      }
    }
  }

  /// Calls one of the package's functions with Dart values.
  Object? call(String function, [List<Object?> arguments = const []]) {
    load();
    return _session.call('$_alias.$function', arguments);
  }

  /// The package's function names.
  List<String> functions() {
    load();
    final names = _session.eval(
      '$_alias |> keys() |> filter(|k| type($_alias[k]) == "Function")',
    );
    return [for (final n in names as List) n as String];
  }

  @override
  String toString() => '<BioLang package $name>';
}

/// The private name a package is imported under: `_` doubled and `-` written
/// `_h`, so no two package names share one (`a-b` and `a_b` did).
String packageAlias(String name) =>
    '__bl_${name.replaceAll('_', '__').replaceAll('-', '_h')}';
