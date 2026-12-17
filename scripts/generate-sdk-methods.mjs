#!/usr/bin/env node
/**
 * Writes one method per builtin into the .NET, Go, Dart, React Native and
 * Rust SDKs, so `session.GcContent(Wire.Dna("ATGC"))` (.NET),
 * `s.GcContent(biolang.DNA("ATGC"))` (Go), `session.gcContent(Dna('ATGC'))`
 * (Dart), `bl.gcContent(dna("ATGC"))` (React Native) and
 * `bl.gc_content(&Dna::new("ATGC"))` (Rust) work, with the builtin's help on
 * hover, beside the by-name `Call`.
 *
 * Built from desktop/src/generated/builtin-metadata.json (`bl metadata`, the
 * native build's builtins, which are the C library's), as the Python stubs
 * are; check-generated.mjs fails when the output is out of date. Each method
 * only calls the builtin by name, so a builtin's behaviour stays in the
 * engine and the SDKs carry no second copy of it.
 *
 * Also writes, for each SDK's conformance run, a table that sends the
 * `call` steps of sdk/conformance/cases.json through these methods.
 *
 *   node scripts/generate-sdk-methods.mjs
 *
 * Naming (also written in each generated file's header):
 *   - The builtin's snake_case name in the language's case: GcContent (.NET,
 *     Go), gcContent (Dart), gc_content (Rust, which adds "_builtin" where
 *     the others add "Builtin", and a second method ending "_with" for a
 *     builtin's optional parameters).
 *   - A name the session already uses (Eval, Call, Close...), that the
 *     language reserves, or that go vet expects to have a standard signature
 *     (Format, Scan...) gets "Builtin" added: EvalBuiltin, assertBuiltin.
 *   - Two builtins that would get the same name: the one first in name order
 *     keeps it, the next gets "Builtin" added (and so on).
 *   - Parameter names come from the builtin's signature, in camelCase;
 *     a reserved one gets "Arg" added, a missing or repeated one is argN,
 *     a record of options ({ambiguous}?) is "options".
 */

import { readFile, writeFile } from "node:fs/promises";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { RETURN_TYPES, isIdentifier, parameterNames, returnTypeOf, slotsOf } from "./lib/builtin-shapes.mjs";

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const metadataFile = path.join(root, "desktop", "src", "generated", "builtin-metadata.json");
const casesFile = path.join(root, "sdk", "conformance", "cases.json");
const outputs = {
  dotnet: path.join(root, "sdk", "dotnet", "BioLang", "Builtins.g.cs"),
  dotnetCases: path.join(root, "sdk", "dotnet", "BioLang.Conformance", "Methods.g.cs"),
  go: path.join(root, "sdk", "go", "builtins_gen.go"),
  goCases: path.join(root, "sdk", "go", "methods_gen_test.go"),
  dart: path.join(root, "sdk", "dart", "lib", "src", "builtins.g.dart"),
  dartCases: path.join(root, "sdk", "dart", "test", "methods.g.dart"),
  reactNative: path.join(root, "sdk", "react-native", "src", "builtins.g.ts"),
  rust: path.join(root, "sdk", "rust", "src", "builtins_gen.rs"),
  rustCases: path.join(root, "sdk", "rust", "tests", "conformance", "methods_gen.rs"),
};
const COMMAND = "node scripts/generate-sdk-methods.mjs";

// ---------------------------------------------------------------------------
// Reserved names

const CSHARP_KEYWORDS = new Set(`abstract as base bool break byte case catch char checked class const
  continue decimal default delegate do double else enum event explicit extern false finally fixed float
  for foreach goto if implicit in int interface internal is lock long namespace new null object operator
  out override params private protected public readonly ref return sbyte sealed short sizeof stackalloc
  static string struct switch this throw true try typeof uint ulong unchecked unsafe ushort using virtual
  void volatile while`.split(/\s+/));
// Session's own members (Session.cs), object's, and the helpers below.
const CSHARP_MEMBERS = new Set(`Session Eval EvalAsync Call Get Set OnOutput Interrupt Dispose EngineVersion
  InterfaceVersion LibraryMatches Equals GetHashCode GetType ToString MemberwiseClone ReferenceEquals
  Finalize Run Id CallState InterruptUntilFinished InvokeBuiltin InvokeVariadic Returned`.split(/\s+/));

const GO_KEYWORDS = new Set(`break case chan const continue default defer else fallthrough for func go goto
  if import interface map package range return select struct switch type var any append bool byte cap
  clear close complex complex64 complex128 copy delete error false float32 float64 imag int int8 int16
  int32 int64 iota len make max min new nil panic print println real recover rune string true uint uint8
  uint16 uint32 uint64 uintptr comparable s`.split(/\s+/));
// Session's exported methods and field (biolang.go); the method names go vet's
// stdmethods check holds to a standard signature; and String and Error, which
// would read as fmt.Stringer and error.
const GO_MEMBERS = new Set(`Eval EvalContext Call Get Set Interrupt Close Output Format GobDecode GobEncode
  MarshalJSON MarshalXML Peek ReadByte ReadFrom ReadRune Scan Seek UnmarshalJSON UnmarshalXML UnreadByte
  UnreadRune WriteByte WriteTo Is As Unwrap String Error`.split(/\s+/));

const DART_KEYWORDS = new Set(`abstract as assert async await base break case catch class const continue
  covariant default deferred do dynamic else enum export extends extension external factory false final
  finally for Function get hide if implements import in interface is late library mixin new null of on
  operator part required rethrow return sealed set show static super switch sync this throw true try type
  typedef var void when while with yield`.split(/\s+/));
// What a method may not be named: the reserved words, await and yield, and
// get, set and operator, which begin a member declaration. (DART_KEYWORDS,
// every keyword, is for parameters, which nobody types.)
const DART_RESERVED = new Set(`assert break case catch class const continue default do else enum extends
  false final finally for if in is new null rethrow return super switch this throw true try var void
  while with await yield get set operator`.split(/\s+/));
// Session's members (session.dart) and Object's: an extension cannot replace them.
const DART_MEMBERS = new Set(`eval call evalAsync interrupt close isClosed hashCode runtimeType toString
  noSuchMethod`.split(/\s+/));
// The dart:core types a typed method returns: a method of the same name would
// hide the type from every method of the extension.
const DART_TYPES = new Set(`int double bool num`.split(/\s+/));

// React Native (TypeScript): reserved words, which cannot name a parameter,
// and the BioLang class's own members (src/session.ts) and Object's, which a
// builtin method may not replace.
const JS_KEYWORDS = new Set(`arguments await break case catch class const continue debugger default delete do
  else enum eval export extends false finally for function if implements import in instanceof interface let
  new null package private protected public return static super switch this throw true try typeof var void
  while with yield`.split(/\s+/));
const RN_MEMBERS = new Set(`constructor evalValue evalValueAsync callValue callValueAsync run runAsync
  getValue setValue interrupt dispose disposed session runtimeVersion hasOwnProperty isPrototypeOf
  propertyIsEnumerable toLocaleString toString valueOf __proto__ __defineGetter__ __defineSetter__
  __lookupGetter__ __lookupSetter__`.split(/\s+/));

const words = (snake) => snake.split("_").filter(Boolean);
const capital = (word) => word.charAt(0).toUpperCase() + word.slice(1);
const pascal = (snake) => words(snake).map(capital).join("");
const camel = (snake) => {
  const name = pascal(snake);
  return name.charAt(0).toLowerCase() + name.slice(1);
};

/** Method names for every builtin in one language, collisions resolved in name order. */
function methodNames(builtins, convert, reserved) {
  const taken = new Set();
  const names = new Map();
  for (const builtin of builtins) {
    let candidate = convert(builtin.name);
    if (!isIdentifier(candidate)) throw new Error(`builtin '${builtin.name}' has no method name`);
    while (reserved.has(candidate) || taken.has(candidate)) candidate += "Builtin";
    taken.add(candidate);
    names.set(builtin.name, candidate);
  }
  return names;
}

// ---------------------------------------------------------------------------
// Text for doc comments

const oneLine = (text) => (text ?? "").replace(/\s+/g, " ").trim();
const xml = (text) => text.replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;");
const markdown = (text) => text.replace(/([\\`*\[\]<>])/g, "\\$1");
// The summary, or null where it only names the builtin's group, which says
// nothing a reader needs.
const summaryOf = (builtin) => {
  const summary = oneLine(builtin.summary);
  return !summary || /^(BioLang \w+ builtin|Registered BioLang builtin.*)\.$/.test(summary)
    ? null
    : summary;
};
const exampleLines = (builtin) => (builtin.example ? builtin.example.split(/\r?\n/) : []);

/** What the signature says of one parameter beyond its bare name, or "". */
function slotNote(slot) {
  const shown = (slot.text ?? "").replace(/\?$/, "").trim();
  if (slot.record) return `a record of options, ${shown}`;
  if (shown.includes("=")) return `default ${shown.split("=").slice(1).join("=").trim()}`;
  return shown && !isIdentifier(shown) ? shown : "";
}

/** What a typed method's doc says it returns; `host` is the type as the doc shows it. */
function returnsText(builtin, type, host) {
  const shown = oneLine(builtin.returnType);
  const detail = shown !== type ? ` (${shown})` : "";
  const widened = type === "Float" ? "; an Int result is widened" : "";
  return `Returns the BioLang ${type}${detail} as ${host}${widened}.`;
}

/** A line on one parameter: whether it is needed, and its note. */
function slotHelp(slot) {
  const note = slotNote(slot);
  return `${slot.required ? "Required" : "Optional"}${note ? `: ${note}` : ""}.`;
}

// ---------------------------------------------------------------------------
// .NET

function dotnet(builtins) {
  const names = methodNames(builtins, pascal, CSHARP_MEMBERS);
  const out = [
    `// <auto-generated>`,
    `// Generated by scripts/generate-sdk-methods.mjs from \`bl metadata\`; do not edit.`,
    `// Regenerate with: ${COMMAND}`,
    `//`,
    `// One method per builtin of the C library, each calling it by name, as`,
    `// Session.Call does, and returning its value or throwing BioLangException.`,
    `// Names: the builtin's name in PascalCase (gc_content is GcContent). A name`,
    `// Session already has (Eval, Call, Get, Set...) or that another builtin took`,
    `// first, in name order, gets "Builtin" added (EvalBuiltin). Parameters: the`,
    `// signature's names in camelCase; a C# keyword gets "Arg" added; a missing`,
    `// one is argN; a record of options ({ambiguous}?) is "options".`,
    `// Required parameters come first; optional ones default to null, which means`,
    `// "not given" (trailing nulls are left off the call); an unbounded builtin`,
    `// takes the rest as params.`,
    `// Returns: where the builtin's metadata and signature agree on one type, the`,
    `// method returns it (double, long, bool, string, Dna, Rna, Protein,`,
    `// JsonArray, Table, JsonObject) and throws BioLangException of kind`,
    `// ReturnTypeError for a value of another type; an Int is widened to a`,
    `// double. Otherwise it returns the JsonNode? as Call does.`,
    `// </auto-generated>`,
    ``,
    `#nullable enable`,
    ``,
    `using System.Text.Json.Nodes;`,
    ``,
    `namespace BioLang;`,
    ``,
    `public sealed partial class Session`,
    `{`,
  ];
  for (const builtin of builtins) {
    const shape = slotsOf(builtin);
    const params = parameterNames(shape, camel, CSHARP_KEYWORDS);
    const method = names.get(builtin.name);
    const declared = shape.slots.map((slot, i) => (slot.required
      ? `JsonNode? ${params.slots[i]}`
      : `JsonNode? ${params.slots[i]} = null`));
    if (shape.rest) declared.push(`params JsonNode?[]? ${params.rest}`);
    const fixed = params.slots.join(", ");
    const body = shape.rest
      ? `InvokeVariadic(${JSON.stringify(builtin.name)}, [${fixed}], ${params.rest})`
      : `InvokeBuiltin(${JSON.stringify(builtin.name)}, ${builtin.arity.minimum}, [${fixed}])`;
    out.push(`    /// <summary>${xml(summaryOf(builtin) ?? `Calls the BioLang builtin ${builtin.name}.`)}</summary>`);
    out.push(`    /// <remarks>`);
    out.push(`    /// <para>BioLang: <c>${xml(oneLine(builtin.signature))}</c></para>`);
    const example = exampleLines(builtin);
    if (example.length) {
      out.push(`    /// <code>`);
      for (const line of example) out.push(`    /// ${xml(line)}`);
      out.push(`    /// </code>`);
    }
    out.push(`    /// </remarks>`);
    shape.slots.forEach((slot, i) => {
      out.push(`    /// <param name="${params.slots[i]}">${xml(slotHelp(slot))}</param>`);
    });
    if (shape.rest) {
      out.push(`    /// <param name="${params.rest}">Any number more.</param>`);
    }
    const type = returnTypeOf(builtin);
    if (type) {
      out.push(`    /// <returns>${xml(returnsText(builtin, type, "\u0000")).replace("\u0000", `<c>${xml(RETURN_TYPES[type].dotnet)}</c>`)}</returns>`);
      out.push(`    /// <exception cref="BioLangException">The call failed, or (kind ReturnTypeError) gave a value of another type.</exception>`);
      out.push(`    public ${RETURN_TYPES[type].dotnet} ${method}(${declared.join(", ")}) =>`);
      out.push(`        ReturnType.${RETURN_TYPES[type].helper}(${JSON.stringify(builtin.name)}, ${body});`);
    } else {
      out.push(`    /// <returns>The value${builtin.returnType ? ` (${xml(oneLine(builtin.returnType))})` : ""}, in the wire format.</returns>`);
      out.push(`    public JsonNode? ${method}(${declared.join(", ")}) =>`);
      out.push(`        ${body};`);
    }
    out.push(``);
  }
  out.push(`}`, ``);
  return { text: out.join("\n"), names };
}

function dotnetCases(builtins, names, used) {
  const out = [
    `// <auto-generated>`,
    `// Generated by scripts/generate-sdk-methods.mjs; do not edit.`,
    `// Regenerate with: ${COMMAND}`,
    `// The generated methods for the builtins sdk/conformance/cases.json calls,`,
    `// so Program.cs can run each call step through them as well as through Call.`,
    `// </auto-generated>`,
    ``,
    `#nullable enable`,
    ``,
    `using System.Text.Json.Nodes;`,
    `using BioLang;`,
    ``,
    `static class Methods`,
    `{`,
    `    /// <summary>For each builtin: the fewest and most arguments (-1: no limit), and its method.</summary>`,
    `    public static readonly Dictionary<string, (int Minimum, int Maximum, Func<Session, JsonNode?[], JsonNode?> Call)> ByBuiltin = new()`,
    `    {`,
  ];
  for (const builtin of builtins.filter((b) => used.has(b.name))) {
    const shape = slotsOf(builtin);
    const args = shape.slots.map((slot, i) => (slot.required ? `a[${i}]` : `a.Length > ${i} ? a[${i}] : null`));
    if (shape.rest) args.push(`a[${shape.slots.length}..]`);
    const maximum = shape.rest ? -1 : shape.slots.length;
    // A typed method's value goes back to the wire format to be compared.
    const invoked = `s.${names.get(builtin.name)}(${args.join(", ")})`;
    const call = returnTypeOf(builtin) ? `Wire.From(${invoked})` : invoked;
    out.push(`        [${JSON.stringify(builtin.name)}] = (${builtin.arity.minimum}, ${maximum}, (s, a) => ${call}),`);
  }
  out.push(`    };`, `}`, ``);
  return out.join("\n");
}

// ---------------------------------------------------------------------------
// Go

function go(builtins) {
  const names = methodNames(builtins, pascal, GO_MEMBERS);
  const out = [
    `// Code generated by scripts/generate-sdk-methods.mjs from bl metadata. DO NOT EDIT.`,
    ``,
    `// Regenerate with: ${COMMAND}`,
    `//`,
    `// One method per builtin of the C library, each calling it by name, as`,
    `// Session.Call does. Names: the builtin's name in CamelCase (gc_content is`,
    `// GcContent). A name Session already has (Eval, Call, Close, Output...),`,
    `// one go vet expects a standard signature for (Format, Scan...), String,`,
    `// Error, or one another builtin took first, in name order, gets "Builtin"`,
    `// added (FormatBuiltin). Parameters: the signature's names in camelCase; a`,
    `// Go keyword or predeclared name gets "Arg" added; a missing one is argN.`,
    `// Required parameters come first. Go has no optional parameters, so the`,
    `// optional ones, and the rest of an unbounded builtin, are a final ...any,`,
    `// in the signature's order.`,
    `// Returns: where the builtin's metadata and signature agree on one type, the`,
    `// method returns it (float64, int64, bool, string, DNA, RNA, Protein, []any,`,
    `// Table, map[string]any), and a value of another type is an *Error of kind`,
    `// ReturnTypeError; an Int is widened to a float64. Otherwise it returns any,`,
    `// as Call does.`,
    ``,
    `package biolang`,
    ``,
  ];
  for (const builtin of builtins) {
    const shape = slotsOf(builtin);
    const method = names.get(builtin.name);
    const required = shape.slots.filter((slot) => slot.required);
    const optional = shape.slots.filter((slot) => !slot.required);
    const params = parameterNames(shape, camel, GO_KEYWORDS);
    const requiredNames = params.slots.slice(0, required.length);
    const optionalNames = params.slots.slice(required.length);
    let tail = null;
    if (shape.rest) tail = required.length === shape.slots.length ? params.rest : "rest";
    if (optional.length) tail = optional.length === 1 && !shape.rest ? optionalNames[0] : "optional";
    // The tail's name must not repeat a required one.
    if (tail && requiredNames.includes(tail)) tail += "Arg";
    const declared = requiredNames.map((name) => `${name} any`);
    if (tail) declared.push(`${tail} ...any`);
    let call;
    if (!tail) call = [JSON.stringify(builtin.name), ...requiredNames].join(", ");
    else if (!requiredNames.length) call = `${JSON.stringify(builtin.name)}, ${tail}...`;
    else call = `${JSON.stringify(builtin.name)}, append([]any{${requiredNames.join(", ")}}, ${tail}...)...`;
    const summary = summaryOf(builtin);
    out.push(`// ${method} calls the BioLang builtin ${builtin.name}.${summary ? ` ${summary}` : ""}`);
    out.push(`//`);
    out.push(`//\t${oneLine(builtin.signature)}`);
    const example = exampleLines(builtin);
    if (example.length) {
      out.push(`//`, `// Example, in BioLang:`, `//`);
      for (const line of example) out.push(line.trim() ? `//\t${line}` : `//`);
    }
    if (shape.rest) {
      out.push(`//`, `// ${tail} is any number more arguments.`);
    } else if (optional.length === 1) {
      const note = slotNote(optional[0]);
      out.push(`//`, `// ${tail} is optional${note ? ` (${note})` : ""}: pass one value or none.`);
    } else if (optional.length) {
      const listed = optional.map((slot, i) => {
        const note = slotNote(slot);
        return note ? `${optionalNames[i]} (${note})` : optionalNames[i];
      });
      out.push(`//`, `// optional is up to ${optional.length} more arguments, in this order: ${listed.join(", ")}.`);
    }
    const type = returnTypeOf(builtin);
    if (type) {
      out.push(`//`, `// ${returnsText(builtin, type, RETURN_TYPES[type].go)} A value of another type is an *Error of kind ReturnTypeError.`);
      out.push(`func (s *Session) ${method}(${declared.join(", ")}) (${RETURN_TYPES[type].go}, error) {`);
      out.push(`\treturn as${RETURN_TYPES[type].helper}(${JSON.stringify(builtin.name)})(s.Call(${call}))`);
    } else {
      out.push(`func (s *Session) ${method}(${declared.join(", ")}) (any, error) {`);
      out.push(`\treturn s.Call(${call})`);
    }
    out.push(`}`, ``);
  }
  return { text: out.join("\n"), names };
}

function goCases(builtins, names, used) {
  const out = [
    `// Code generated by scripts/generate-sdk-methods.mjs. DO NOT EDIT.`,
    ``,
    `// Regenerate with: ${COMMAND}`,
    `// The generated methods for the builtins sdk/conformance/cases.json calls,`,
    `// so TestConformance can run each call step through them as well as Call.`,
    ``,
    `package biolang`,
    ``,
    `type methodCase struct {`,
    `\tminimum, maximum int // maximum -1: no limit`,
    `\tcall             func(s *Session, a []any) (any, error)`,
    `}`,
    ``,
    `var methodCases = map[string]methodCase{`,
  ];
  for (const builtin of builtins.filter((b) => used.has(b.name))) {
    const shape = slotsOf(builtin);
    const required = shape.slots.filter((slot) => slot.required).length;
    const tail = shape.rest || required < shape.slots.length;
    const args = Array.from({ length: required }, (_, i) => `a[${i}]`);
    if (tail) args.push(`a[${required}:]...`);
    const maximum = shape.rest ? -1 : shape.slots.length;
    // One field a line, so gofmt has nothing to align.
    out.push(
      `\t${JSON.stringify(builtin.name)}: {`,
      `\t\t${builtin.arity.minimum},`,
      `\t\t${maximum},`,
      `\t\tfunc(s *Session, a []any) (any, error) { return s.${names.get(builtin.name)}(${args.join(", ")}) },`,
      `\t},`,
    );
  }
  out.push(`}`, ``);
  return out.join("\n");
}

// ---------------------------------------------------------------------------
// Dart

/** Dart parameters and the list built from them, split one per line when long. */
function dartMethod(header, required, optional, rest, invoke, items) {
  const parameters = [
    ...required.map((name) => `Object? ${name}`),
  ];
  const optionals = [
    ...optional.map((name) => `Object? ${name}`),
    ...(rest ? [`List<Object?> ${rest} = const []`] : []),
  ];
  const flat = `${parameters.join(", ")}${optionals.length ? `${parameters.length ? ", " : ""}[${optionals.join(", ")}]` : ""}`;
  const lines = [];
  // Laid out as `dart format` lays it out (the package's language version
  // takes the short style), so the file passes pub.dev's format check.
  const whole = `  ${header}(${flat}) => ${invoke}[${items.join(", ")}]);`;
  if (whole.length <= 80) return [whole];
  if (`  ${header}(${flat}) =>`.length <= 80) {
    lines.push(`  ${header}(${flat}) =>`);
  } else {
    lines.push(`  ${header}(`);
    parameters.forEach((p, i) => {
      const last = i === parameters.length - 1;
      lines.push(`    ${p}${last && optionals.length ? ", [" : ","}`);
    });
    if (optionals.length) {
      if (!parameters.length) lines[lines.length - 1] += "[";
      optionals.forEach((p) => lines.push(`    ${p},`));
      lines.push(`  ]) =>`);
    } else {
      lines.push(`  ) =>`);
    }
  }
  const call = `      ${invoke}[${items.join(", ")}]);`;
  if (call.length <= 80) lines.push(call);
  else {
    lines.push(`      ${invoke}[`);
    for (const item of items) lines.push(`        ${item},`);
    lines.push(`      ]);`);
  }
  return lines;
}

/**
 * The helpers the typed methods call through, one per type some method
 * returns (an unused private function is an analyzer warning).
 */
function dartTypedHelpers(builtins) {
  const used = new Set(builtins.map(returnTypeOf).filter(Boolean));
  if (!used.size) return [];
  const out = [
    `// The typed methods call through these; required is null for a builtin`,
    `// that takes any number of arguments.`,
    `Object? _returned(`,
    `        Session session, String name, int? required, List<Object?> arguments) =>`,
    `    required == null`,
    `        ? _invokeRest(session, name, arguments)`,
    `        : _invoke(session, name, required, arguments);`,
    ``,
    `BioLangException _wrongType(String name, String type, Object? value) =>`,
    `    BioLangException(`,
    `        'ReturnTypeError', '$name returned \${_typeName(value)}, not $type');`,
    ``,
    `String _typeName(Object? value) => switch (value) {`,
    `      null => 'Nil',`,
    `      bool() => 'Bool',`,
    `      int() => 'Int',`,
    `      double() => 'Float',`,
    `      String() => 'Str',`,
    `      Dna() => 'DNA',`,
    `      Rna() => 'RNA',`,
    `      Protein() => 'Protein',`,
    `      Set() => 'Set',`,
    `      List() => 'List',`,
    `      BlTuple() => 'Tuple',`,
    `      BlTable() => 'Table',`,
    `      Matrix() => 'Matrix',`,
    `      Opaque(:final type) => type,`,
    `      Map() => 'Record',`,
    `      _ => value.runtimeType.toString(),`,
    `    };`,
    ``,
  ];
  if ([...used].some((type) => type !== "Float")) {
    out.push(
      `T _typed<T>(String type, Session session, String name, int? required,`,
      `    List<Object?> arguments) {`,
      `  final value = _returned(session, name, required, arguments);`,
      `  if (value is T) return value;`,
      `  throw _wrongType(name, type, value);`,
      `}`,
      ``,
    );
  }
  for (const type of Object.keys(RETURN_TYPES)) {
    if (!used.has(type)) continue;
    const host = RETURN_TYPES[type].dart;
    const helper = `_${RETURN_TYPES[type].helper.toLowerCase()}`;
    if (type === "Float") {
      out.push(
        `// A Float may come back as an Int (the sum of Ints, say): it is widened.`,
        `double _float(`,
        `    Session session, String name, int? required, List<Object?> arguments) {`,
        `  final value = _returned(session, name, required, arguments);`,
        `  if (value is double) return value;`,
        `  if (value is int) return value.toDouble();`,
        `  throw _wrongType(name, 'Float', value);`,
        `}`,
        ``,
      );
      continue;
    }
    const head = `${host} ${helper}(Session s, String name, int? required, List<Object?> arguments) =>`;
    if (head.length <= 80) out.push(head);
    else out.push(`${host} ${helper}(`, `        Session s, String name, int? required, List<Object?> arguments) =>`);
    out.push(`    _typed<${host}>('${type}', s, name, required, arguments);`, ``);
  }
  return out;
}

function dart(builtins) {
  const names = methodNames(builtins, camel, new Set([...DART_RESERVED, ...DART_MEMBERS, ...DART_TYPES]));
  const reserved = new Set([...DART_KEYWORDS, ...DART_MEMBERS]);
  const out = [
    `// Generated by scripts/generate-sdk-methods.mjs from \`bl metadata\`; do not edit.`,
    `// Regenerate with: ${COMMAND}`,
    `//`,
    `// One method per builtin of the C library, each calling it by name, as`,
    `// Session.call does. Names: the builtin's name in lowerCamelCase (gc_content`,
    `// is gcContent). A name Session or Object already has (eval, call, close...),`,
    `// a Dart keyword, a dart:core type a method returns (int, bool), or one`,
    `// another builtin took first, in name order, gets "Builtin" added`,
    `// (assertBuiltin, intBuiltin). Parameters: the signature's names in`,
    `// camelCase; a keyword gets "Arg" added; a missing one is argN; a record`,
    `// of options ({ambiguous}?) is "options". Required parameters come first;`,
    `// optional ones are optional positional, where null means "not given"`,
    `// (trailing nulls are left off the call); an unbounded builtin takes the`,
    `// rest as a list.`,
    `// Returns: where the builtin's metadata and signature agree on one type, the`,
    `// method returns it (double, int, bool, String, Dna, Rna, Protein,`,
    `// List<Object?>, BlTable, Map<String, Object?>) and throws a`,
    `// BioLangException of kind ReturnTypeError for a value of another type; an`,
    `// int is widened to a double. Otherwise it returns Object?, as call does.`,
    ``,
    `import 'session.dart';`,
    `import 'values.dart';`,
    ``,
    `Object? _invoke(`,
    `    Session session, String name, int required, List<Object?> arguments) {`,
    `  var count = arguments.length;`,
    `  while (count > required && arguments[count - 1] == null) {`,
    `    count--;`,
    `  }`,
    `  return session.call(name, arguments.sublist(0, count));`,
    `}`,
    ``,
    `Object? _invokeRest(Session session, String name, List<Object?> arguments) =>`,
    `    session.call(name, arguments);`,
    ``,
    ...dartTypedHelpers(builtins),
    `/// Every BioLang builtin as a method of [Session]: \`session.gcContent(dna)\``,
    `/// is \`session.call('gc_content', [dna])\`.`,
    `extension SessionBuiltins on Session {`,
  ];
  for (const builtin of builtins) {
    const shape = slotsOf(builtin);
    const params = parameterNames(shape, camel, reserved);
    const method = names.get(builtin.name);
    const requiredCount = shape.slots.filter((slot) => slot.required).length;
    const required = params.slots.slice(0, requiredCount);
    const optional = params.slots.slice(requiredCount);
    const summary = summaryOf(builtin);
    out.push(`  /// ${summary ? markdown(summary) : `Calls the BioLang builtin \`${builtin.name}\`.`}`);
    out.push(`  ///`);
    out.push(`  /// BioLang: \`${oneLine(builtin.signature).replace(/`/g, "'")}\``);
    const example = exampleLines(builtin);
    if (example.length) {
      out.push(`  ///`, `  /// \`\`\`biolang`);
      for (const line of example) out.push(line ? `  /// ${line}` : `  ///`);
      out.push(`  /// \`\`\``);
    }
    const helped = shape.slots
      .map((slot, i) => (!slot.required || slotNote(slot) ? `\`${params.slots[i]}\`: ${markdown(slotHelp(slot))}` : null))
      .filter(Boolean);
    if (shape.rest) helped.push(`\`${params.rest}\`: any number more, as a list.`);
    if (helped.length) {
      out.push(`  ///`);
      for (const line of helped) out.push(`  /// - ${line}`);
    }
    const name = JSON.stringify(builtin.name).replace(/^"|"$/g, "'");
    const type = returnTypeOf(builtin);
    let invoke;
    if (type) {
      // Typed: the helper calls the builtin and checks the value's type.
      invoke = `_${RETURN_TYPES[type].helper.toLowerCase()}(this, ${name}, ${shape.rest ? "null" : requiredCount}, `;
    } else {
      invoke = shape.rest
        ? `_invokeRest(this, ${name}, `
        : `_invoke(this, ${name}, ${requiredCount}, `;
    }
    if (type) {
      out.push(`  ///`, `  /// ${markdown(returnsText(builtin, type, "\u0000")).replace("\u0000", `\`${RETURN_TYPES[type].dart}\``)} Throws a [BioLangException] of kind \`ReturnTypeError\` for a value of another type.`);
    }
    const items = shape.rest ? [...params.slots, `...${params.rest}`] : params.slots;
    out.push(...dartMethod(`${type ? RETURN_TYPES[type].dart : "Object?"} ${method}`, required, optional, shape.rest ? params.rest : null, invoke, items));
    out.push(``);
  }
  out[out.length - 1] = `}`;
  out.push(``);
  return { text: out.join("\n"), names };
}

function dartCases(builtins, names, used) {
  const out = [
    `// Generated by scripts/generate-sdk-methods.mjs; do not edit.`,
    `// Regenerate with: ${COMMAND}`,
    `// The generated methods for the builtins sdk/conformance/cases.json calls,`,
    `// so conformance_test.dart can run each call step through them as well as`,
    `// through call.`,
    ``,
    `import 'package:biolang/biolang.dart';`,
    ``,
    `/// Argument [i], or null (not given) past the end.`,
    `Object? _at(List<Object?> a, int i) => i < a.length ? a[i] : null;`,
    ``,
    `/// For each builtin: the fewest and most arguments (-1: no limit), and its`,
    `/// method.`,
    `final methodCases =`,
    `    <String, (int, int, Object? Function(Session, List<Object?>))>{`,
  ];
  for (const builtin of builtins.filter((b) => used.has(b.name))) {
    const shape = slotsOf(builtin);
    const args = shape.slots.map((slot, i) => (slot.required ? `a[${i}]` : `_at(a, ${i})`));
    if (shape.rest) args.push(`a.sublist(${shape.slots.length})`);
    const maximum = shape.rest ? -1 : shape.slots.length;
    const method = `(s, a) => s.${names.get(builtin.name)}(${args.join(", ")})`;
    const line = `  '${builtin.name}': (${builtin.arity.minimum}, ${maximum}, ${method}),`;
    if (line.length <= 80) out.push(line);
    else out.push(`  '${builtin.name}': (`, `    ${builtin.arity.minimum},`, `    ${maximum},`, `    ${method}`, `  ),`);
  }
  out.push(`};`, ``);
  return out.join("\n");
}

// ---------------------------------------------------------------------------
// React Native (TypeScript)

/** Text safe inside a JSDoc comment. */
const jsdoc = (text) => text.replace(/\*\//g, "*\\/");

function reactNative(builtins) {
  const names = methodNames(builtins, camel, RN_MEMBERS);
  const out = [
    `// Generated by scripts/generate-sdk-methods.mjs from \`bl metadata\`; do not edit.`,
    `// Regenerate with: ${COMMAND}`,
    `//`,
    `// One method per builtin of the C library, each calling it by name, as`,
    `// BioLang.callValue does (src/session.ts adds them to the class from`,
    `// BUILTIN_METHODS). Names: the builtin's name in lowerCamelCase (gc_content`,
    `// is gcContent). A name the BioLang class or Object already has (evalValue,`,
    `// run, toString...), or that another builtin took first, in name order,`,
    `// gets "Builtin" added. Parameters: the signature's names in camelCase; a`,
    `// reserved word gets "Arg" added; a missing one is argN; a record of options`,
    `// ({ambiguous}?) is "options". Required parameters come first; an optional`,
    `// one left undefined is not given (trailing ones are left off the call); an`,
    `// unbounded builtin takes the rest as more arguments.`,
    ``,
    `import type { BioJsValue } from './values';`,
    ``,
    `/** Every BioLang builtin as a method: \`bl.gcContent(seq)\` is \`bl.callValue('gc_content', [seq])\`. */`,
    `export interface BioLangBuiltins {`,
  ];
  const table = [];
  for (const builtin of builtins) {
    const shape = slotsOf(builtin);
    const params = parameterNames(shape, camel, JS_KEYWORDS);
    const method = names.get(builtin.name);
    const required = shape.slots.filter((slot) => slot.required).length;
    const summary = summaryOf(builtin);
    out.push(`  /**`);
    out.push(`   * ${jsdoc(summary ?? `Calls the BioLang builtin \`${builtin.name}\`.`)}`);
    out.push(`   *`);
    out.push(`   * BioLang: \`${jsdoc(oneLine(builtin.signature).replace(/`/g, "'"))}\``);
    const example = exampleLines(builtin);
    if (example.length) {
      out.push(`   *`, `   * \`\`\`biolang`);
      for (const line of example) out.push(line ? `   * ${jsdoc(line)}` : `   *`);
      out.push(`   * \`\`\``);
    }
    shape.slots.forEach((slot, i) => {
      if (!slot.required || slotNote(slot)) out.push(`   * @param ${params.slots[i]} ${jsdoc(slotHelp(slot))}`);
    });
    if (shape.rest) out.push(`   * @param ${params.rest} Any number more.`);
    out.push(`   */`);
    const declared = shape.slots.map((slot, i) => `${params.slots[i]}${slot.required ? "" : "?"}: unknown`);
    if (shape.rest) declared.push(`...${params.rest}: unknown[]`);
    out.push(`  ${method}(${declared.join(", ")}): BioJsValue;`);
    table.push(`  [${JSON.stringify(method)}, ${JSON.stringify(builtin.name)}, ${required}, ${shape.rest ? -1 : shape.slots.length}],`);
  }
  out.push(`}`, ``);
  out.push(`/** [method, builtin, required arguments, most arguments or -1 for any number]. */`);
  out.push(`export const BUILTIN_METHODS: ReadonlyArray<readonly [string, string, number, number]> = [`);
  out.push(...table);
  out.push(`];`, ``);
  return { text: out.join("\n"), names };
}

// ---------------------------------------------------------------------------
// Rust

// Strict and reserved keywords (2021 and 2024 editions): neither a method
// nor a parameter may be one.
const RUST_KEYWORDS = new Set(`as abstract async await become box break const continue crate do dyn else enum
  extern false final fn for gen if impl in let loop macro match mod move mut override priv pub ref return
  self Self static struct super trait true try type typeof unsafe unsized use virtual where while
  yield`.split(/\s+/));
// Session's own methods (sdk/rust/src/session.rs), public and private, and
// the methods of the standard traits, which a method of the same name would
// be mistaken for.
const RUST_MEMBERS = new Set(`new version builtin_names set_output submit run eval eval_timeout call call_with
  get set interrupt fmt clone clone_from eq ne hash drop deref default from into try_from try_into to_string
  to_owned borrow as_ref type_id cmp partial_cmp lt le gt ge add sub mul div rem neg not index next from_str
  into_iter`.split(/\s+/));

/** A Rust doc comment's text: Markdown, with nothing rustdoc reads as a link or tag. */
const rustdoc = (text) => markdown(text);

/**
 * The Rust method names: the builtin's own (snake_case already); a keyword or
 * a Session member gets "_builtin" added. For a builtin with optional
 * parameters, the second method that takes them is the name with "_with"
 * added, made unique against every other method the same way.
 */
function rustNames(builtins) {
  const reserved = new Set([...RUST_KEYWORDS, ...RUST_MEMBERS]);
  const names = methodNames(builtins, (name) => name, reserved);
  // methodNames adds "Builtin"; Rust wants snake_case.
  for (const [builtin, name] of names) names.set(builtin, name.replace(/(Builtin)+$/, (m) => "_builtin".repeat(m.length / 7)));
  const taken = new Set([...names.values(), ...reserved]);
  const withNames = new Map();
  for (const builtin of builtins) {
    const shape = slotsOf(builtin);
    if (!shape.slots.some((slot) => !slot.required)) continue;
    let candidate = `${names.get(builtin.name)}_with`;
    while (taken.has(candidate)) candidate += "_builtin";
    taken.add(candidate);
    withNames.set(builtin.name, candidate);
  }
  return { names, withNames };
}

function rust(builtins) {
  const { names, withNames } = rustNames(builtins);
  const out = [
    `// Generated by scripts/generate-sdk-methods.mjs from \`bl metadata\`; do not edit.`,
    `// Regenerate with: ${COMMAND}`,
    `//`,
    `// One method per builtin of the engine, each calling it by name, as`,
    `// Session::call does. Names: the builtin's own (gc_content). A Rust keyword`,
    `// or a name Session or a standard trait already has (set, drop, into,`,
    `// to_string...), or one another builtin took first, in name order, gets`,
    `// "_builtin" added (set_builtin). Parameters: the signature's names; a`,
    `// keyword gets "_arg" added; a missing one is argN; a record of options`,
    `// ({ambiguous}?) is "options". Each takes anything that is Into<Value>.`,
    `// Rust has no optional parameters, so a builtin that has some gets two`,
    `// methods: one with the required parameters alone (gc_content), and one`,
    `// with "_with" added that takes the rest as a Vec<Value> in the`,
    `// signature's order (gc_content_with, args![...]). A builtin that takes`,
    `// any number of arguments, and no optional ones, takes them as a final`,
    `// Vec<Value>.`,
    `// Returns: where the builtin's metadata and signature agree on one type, the`,
    `// method returns it (f64, i64, bool, String, Dna, Rna, Protein, Vec<Value>,`,
    `// Table, Record) and an Error of kind ReturnTypeError for a value of another`,
    `// type; an Int is widened to an f64. Otherwise it returns the Value.`,
    ``,
    `#![allow(clippy::too_many_arguments)]`,
    ``,
    `use crate::returns::returned;`,
    `use crate::{Dna, Protein, Record, Result, Rna, Session, Table, Value};`,
    ``,
    `impl Session {`,
  ];
  const usedTypes = new Set();
  for (const builtin of builtins) {
    const shape = slotsOf(builtin);
    const params = parameterNames(shape, (name) => name.toLowerCase(), RUST_KEYWORDS, "_arg");
    const required = shape.slots.filter((slot) => slot.required).length;
    const hasOptional = required < shape.slots.length;
    const requiredNames = params.slots.slice(0, required);
    const type = returnTypeOf(builtin);
    if (type) usedTypes.add(type);
    const returns = type ? RETURN_TYPES[type].rust : "Value";
    const wrap = (call) => (type
      ? `returned(${JSON.stringify(builtin.name)}, ${JSON.stringify(type)}, ${call})`
      : call);
    const fixed = `vec![${requiredNames.map((name) => `${name}.into()`).join(", ")}]`;
    const docs = (extra) => {
      const summary = summaryOf(builtin);
      const lines = [`/// ${summary ? rustdoc(summary) : `Calls the BioLang builtin \`${builtin.name}\`.`}`, `///`];
      lines.push(`/// BioLang: \`${oneLine(builtin.signature).replace(/`/g, "'")}\``);
      const example = exampleLines(builtin);
      if (example.length) {
        lines.push(`///`, "/// ```text");
        for (const line of example) lines.push(line ? `/// ${line}` : `///`);
        lines.push("/// ```");
      }
      lines.push(...extra.map((line) => (line ? `/// ${line}` : `///`)));
      if (type) {
        lines.push(`///`, `/// ${rustdoc(returnsText(builtin, type, "\u0000")).replace("\u0000", `\`${returns}\``)} A value of another type is an [\`Error\`](crate::Error) of kind \`ReturnTypeError\`.`);
      }
      return lines.map((line) => `    ${line}`);
    };
    const declared = requiredNames.map((name) => `${name}: impl Into<Value>`);
    if (!hasOptional && shape.rest) {
      // Any number more, as a Vec.
      const more = params.rest;
      out.push(...docs([``, `\`${more}\`: any number more, \`args![...]\`.`]));
      out.push(`    pub fn ${names.get(builtin.name)}(&self${[...declared, `${more}: Vec<Value>`].map((d) => `, ${d}`).join("")}) -> Result<${returns}> {`);
      out.push(`        ${wrap(`self.call_with(${JSON.stringify(builtin.name)}, ${fixed}, ${more})`)}`);
      out.push(`    }`, ``);
      continue;
    }
    const withName = withNames.get(builtin.name);
    out.push(...docs(hasOptional ? [``, `The optional parameters are taken by [\`${withName}\`](Session::${withName}).`] : []));
    out.push(`    pub fn ${names.get(builtin.name)}(&self${declared.map((d) => `, ${d}`).join("")}) -> Result<${returns}> {`);
    out.push(`        ${wrap(`self.call(${JSON.stringify(builtin.name)}, ${fixed})`)}`);
    out.push(`    }`, ``);
    if (hasOptional) {
      const optional = shape.slots.slice(required).map((slot, i) => {
        const note = slotNote(slot);
        return `\`${params.slots[required + i]}\`${note ? ` (${rustdoc(note)})` : ""}`;
      });
      if (shape.rest) optional.push("then any number more");
      const more = [...requiredNames, params.rest].includes("more") ? "more_args" : "more";
      out.push(...docs([
        ``,
        `[\`${names.get(builtin.name)}\`](Session::${names.get(builtin.name)}) with optional arguments: \`${more}\` is up to ${shape.rest ? "any number" : shape.slots.length - required} more, in this order: ${optional.join(", ")}.`,
      ]));
      out.push(`    pub fn ${withName}(&self${[...declared, `${more}: Vec<Value>`].map((d) => `, ${d}`).join("")}) -> Result<${returns}> {`);
      out.push(`        ${wrap(`self.call_with(${JSON.stringify(builtin.name)}, ${fixed}, ${more})`)}`);
      out.push(`    }`, ``);
    }
  }
  out[out.length - 1] = `}`;
  out.push(``);
  // Only the types some method returns are imported, so none is unused.
  const imported = ["Result", "Session", "Value", ...[...usedTypes].map((t) => RETURN_TYPES[t].rust)]
    .filter((name) => /^[A-Z]\w*$/.test(name) && name !== "String");
  const importLine = out.findIndex((line) => line.startsWith("use crate::{"));
  out[importLine] = `use crate::{${[...new Set(imported)].sort().join(", ")}};`;
  if (!usedTypes.size) out.splice(out.indexOf("use crate::returns::returned;"), 1);
  return { text: out.join("\n"), names, withNames };
}

function rustCases(builtins, { names, withNames }, used) {
  const out = [
    `// Generated by scripts/generate-sdk-methods.mjs; do not edit.`,
    `// Regenerate with: ${COMMAND}`,
    `// The generated methods for the builtins sdk/conformance/cases.json calls,`,
    `// so main.rs can run each call step through them as well as through call.`,
    ``,
    `use biolang::{Result, Session, Value};`,
    ``,
    `/// A method: the session and the arguments in, the value (back as a Value) out.`,
    `pub type Method = fn(&Session, Vec<Value>) -> Result<Value>;`,
    ``,
    `/// For a builtin: the fewest and most arguments (-1: no limit), and its method.`,
    `pub fn method_case(name: &str) -> Option<(usize, isize, Method)> {`,
    `    Some(match name {`,
  ];
  for (const builtin of builtins.filter((b) => used.has(b.name))) {
    const shape = slotsOf(builtin);
    const required = shape.slots.filter((slot) => slot.required).length;
    const hasOptional = required < shape.slots.length;
    const maximum = shape.rest ? -1 : shape.slots.length;
    const back = returnTypeOf(builtin) ? ".map(Value::from)" : "";
    const take = Array.from({ length: required }, () => `a.next().unwrap()`);
    let body;
    if (!hasOptional && !shape.rest) {
      body = `s.${names.get(builtin.name)}(${take.join(", ")})${back}`;
    } else if (!hasOptional) {
      body = `s.${names.get(builtin.name)}(${[...take, "a.collect()"].join(", ")})${back}`;
    } else {
      body = `if a.len() > ${required} { s.${withNames.get(builtin.name)}(${[...take, "a.collect()"].join(", ")})${back} } else { s.${names.get(builtin.name)}(${take.join(", ")})${back} }`;
    }
    out.push(`        ${JSON.stringify(builtin.name)} => (${builtin.arity.minimum}, ${maximum}, |s, a| {`);
    out.push(`            #[allow(unused_mut)]`);
    out.push(`            let mut a = a.into_iter();`);
    out.push(`            ${body}`);
    out.push(`        }),`);
  }
  out.push(`        _ => return None,`, `    })`, `}`, ``);
  return out.join("\n");
}

// ---------------------------------------------------------------------------

const metadata = JSON.parse(await readFile(metadataFile, "utf8"));
const builtins = [...metadata.builtins].sort((a, b) => (a.name < b.name ? -1 : a.name > b.name ? 1 : 0));
const cases = JSON.parse(await readFile(casesFile, "utf8"));
const known = new Set(builtins.map((b) => b.name));
const used = new Set();
for (const testCase of cases.cases) {
  for (const step of testCase.steps) {
    if (step.call && known.has(step.call)) used.add(step.call);
  }
}

const net = dotnet(builtins);
const golang = go(builtins);
const dartLang = dart(builtins);
const rn = reactNative(builtins);
const rs = rust(builtins);
const files = [
  [outputs.dotnet, net.text],
  [outputs.dotnetCases, dotnetCases(builtins, net.names, used)],
  [outputs.go, golang.text],
  [outputs.goCases, goCases(builtins, golang.names, used)],
  [outputs.dart, dartLang.text],
  [outputs.dartCases, dartCases(builtins, dartLang.names, used)],
  [outputs.reactNative, rn.text],
  [outputs.rust, rs.text],
  [outputs.rustCases, rustCases(builtins, rs, used)],
];
for (const [file, text] of files) {
  await writeFile(file, text, "utf8");
}
console.log(`${builtins.length} builtins: ${files.map(([file]) => path.relative(root, file).replace(/\\/g, "/")).join(", ")}`);
// Name the renamed ones, so a new collision is seen when it appears.
for (const [language, names, convert] of [
  [".NET", net.names, pascal],
  ["Go", golang.names, pascal],
  ["Dart", dartLang.names, camel],
  ["React Native", rn.names, camel],
  ["Rust", rs.names, (name) => name],
]) {
  const renamed = builtins
    .filter((b) => names.get(b.name) !== convert(b.name))
    .map((b) => `${b.name} -> ${names.get(b.name)}`);
  console.log(`${language}: ${renamed.length ? renamed.join(", ") : "nothing renamed"}`);
}
