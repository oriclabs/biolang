#!/usr/bin/env node
/**
 * Writes one method per builtin into the .NET, Go, Dart and React Native
 * SDKs, so `session.GcContent(Wire.Dna("ATGC"))` (.NET),
 * `s.GcContent(biolang.DNA("ATGC"))` (Go), `session.gcContent(Dna('ATGC'))`
 * (Dart) and `bl.gcContent(dna("ATGC"))` (React Native) work, with the
 * builtin's help on hover, beside the by-name `Call`.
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
 *     Go), gcContent (Dart).
 *   - A name the session already uses (Eval, Call, Close...), that the
 *     language reserves, or that go vet expects to have a standard signature
 *     (Format, Scan...) gets "Builtin" added: EvalBuiltin, assertBuiltin.
 *   - Two builtins that would get the same name: the one first in name order
 *     keeps it, the next gets "Builtin" added (and so on).
 *   - Parameter names come from the builtin's signature, in camelCase;
 *     a reserved one gets "Arg" added, a missing or repeated one is argN,
 *     a record of options ({ambiguous}?) is "options".
 *
 * Bundled packages: the functions of each package in PACKAGES
 * (scripts/lib/builtin-shapes.mjs; now `apis`), from
 * desktop/src/generated/package-metadata.json, get typed methods the same
 * way, written by the same code, on one accessor per package:
 * `session.Apis.NcbiGene("TP53")` (.NET), `s.Apis().NcbiGene("TP53")` (Go),
 * `session.apis.ncbiGene('TP53')` (Dart), `bl.apis.ncbiGene('TP53')` (React
 * Native). A function is treated as a builtin named "<package>.<function>":
 * a parameter with a default is optional, and the help and return type come
 * from the metadata. On first use in a session the accessor runs
 * `import "apis" as __bl_apis` once, then calls "__bl_apis.ncbi_gene" by
 * name; the private alias keeps the user's own variables apart. An accessor
 * whose name a builtin method or a session member has gets "Package" added.
 * Python and R get theirs from generate-python-stubs.mjs and
 * generate-r-help.mjs; C calls by name (crates/bl-ffi/include/biolang.h).
 * The npm (WebAssembly) package has no package methods yet.
 *
 * A package marked `flat` (apis) also keeps, for compatibility, a method
 * under each function's plain name beside the builtins (session.NcbiGene),
 * calling "ncbi_gene" by name, which the engine resolves by loading the
 * package; none is written where a builtin of that name still exists, as
 * that builtin's method is the same method. The accessor is the documented
 * form.
 */

import { readFile, writeFile } from "node:fs/promises";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { RETURN_TYPES, flatFunctions, isIdentifier, packageAlias, packageFunctions, parameterNames, returnTypeOf, slotsOf } from "./lib/builtin-shapes.mjs";

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const metadataFile = path.join(root, "desktop", "src", "generated", "builtin-metadata.json");
const packageMetadataFile = path.join(root, "desktop", "src", "generated", "package-metadata.json");
const casesFile = path.join(root, "sdk", "conformance", "cases.json");
const outputs = {
  dotnet: path.join(root, "sdk", "dotnet", "BioLang", "Builtins.g.cs"),
  dotnetPackages: path.join(root, "sdk", "dotnet", "BioLang", "Packages.g.cs"),
  dotnetCases: path.join(root, "sdk", "dotnet", "BioLang.Conformance", "Methods.g.cs"),
  go: path.join(root, "sdk", "go", "builtins_gen.go"),
  goPackages: path.join(root, "sdk", "go", "packages_gen.go"),
  goCases: path.join(root, "sdk", "go", "methods_gen_test.go"),
  dart: path.join(root, "sdk", "dart", "lib", "src", "builtins.g.dart"),
  dartPackages: path.join(root, "sdk", "dart", "lib", "src", "packages.g.dart"),
  dartCases: path.join(root, "sdk", "dart", "test", "methods.g.dart"),
  reactNative: path.join(root, "sdk", "react-native", "src", "builtins.g.ts"),
  reactNativePackages: path.join(root, "sdk", "react-native", "src", "packages.g.ts"),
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
  Finalize Run Id CallState InterruptUntilFinished InvokeBuiltin InvokeVariadic Returned Imported`.split(/\s+/));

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

// A builtin is called and named by its name; a package's function is called
// by "__bl_apis.ncbi_gene", named from "ncbi_gene", and shown as
// "apis.ncbi_gene" (scripts/lib/builtin-shapes.mjs).
const callName = (builtin) => builtin.call ?? builtin.name;
const baseName = (builtin) => builtin.function ?? builtin.name;
const kindOf = (builtin) => (builtin.package ? "function" : "builtin");

/** Method names for every builtin in one language, collisions resolved in name order. */
function methodNames(builtins, convert, reserved, suffix = "Builtin") {
  const taken = new Set();
  const names = new Map();
  for (const builtin of builtins) {
    let candidate = convert(baseName(builtin));
    if (!isIdentifier(candidate)) throw new Error(`${kindOf(builtin)} '${builtin.name}' has no method name`);
    while (reserved.has(candidate) || taken.has(candidate)) candidate += suffix;
    taken.add(candidate);
    names.set(builtin.name, candidate);
  }
  return names;
}

/**
 * The accessor's name for each package in one language: the package's name
 * converted, with "Package" added while a builtin method or a session member
 * has it.
 */
function packageAccessors(groups, convert, reserved) {
  const names = new Map();
  for (const [packageName] of groups) {
    let candidate = convert(packageName);
    while (reserved.has(candidate)) candidate += "Package";
    names.set(packageName, candidate);
  }
  return names;
}

// ---------------------------------------------------------------------------
// Text for doc comments

const oneLine = (text) => (text ?? "").replace(/\s+/g, " ").trim();

// Every package accessor also has update and version, which call the
// builtins package_update and package_version with the package's name: the
// SDK's own call, so the package's limits (apis may not write files) do not
// apply to installing it.
const UPDATE_HELP = (name) =>
  `Installs the newest release of the package ${name} from the BioLang Registry, or the release given (an older one rolls back to it), checking its signature and every file's SHA-256; the next session imports it. Returns package_version's record with changed.`;
const VERSION_HELP = (name) =>
  `The versions of the package ${name}: installed (in ~/.biolang/packages), builtin (in this BioLang) and used (the one an import gets).`;
const VERSION_ARGUMENT = `A release such as "1.10.1"; none for the newest.`;
const xml = (text) => text.replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;");
const markdown = (text) => text.replace(/([\\`*\[\]<>])/g, "\\$1");
// The summary, or null where it only names the builtin's group, which says
// nothing a reader needs.
const summaryOf = (builtin) => {
  const summary = oneLine(builtin.summary);
  return !summary || /^(BioLang \w+ builtin|Registered BioLang builtin.*|BioLang package function \w+)\.$/.test(summary)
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

/**
 * One typed method, as lines indented by `indent`. `target` is what the
 * method calls InvokeBuiltin and InvokeVariadic on: "" in Session, or the
 * package class's session once the package is imported.
 */
function dotnetMember(builtin, method, indent, target) {
  const shape = slotsOf(builtin);
  const params = parameterNames(shape, camel, CSHARP_KEYWORDS);
  const declared = shape.slots.map((slot, i) => (slot.required
    ? `JsonNode? ${params.slots[i]}`
    : `JsonNode? ${params.slots[i]} = null`));
  if (shape.rest) declared.push(`params JsonNode?[]? ${params.rest}`);
  const fixed = params.slots.join(", ");
  const body = shape.rest
    ? `${target}InvokeVariadic(${JSON.stringify(callName(builtin))}, [${fixed}], ${params.rest})`
    : `${target}InvokeBuiltin(${JSON.stringify(callName(builtin))}, ${builtin.arity.minimum}, [${fixed}])`;
  const out = [];
  out.push(`/// <summary>${xml(summaryOf(builtin) ?? `Calls the BioLang ${kindOf(builtin)} ${builtin.name}.`)}</summary>`);
  out.push(`/// <remarks>`);
  out.push(`/// <para>BioLang: <c>${xml(oneLine(builtin.signature))}</c></para>`);
  const example = exampleLines(builtin);
  if (example.length) {
    out.push(`/// <code>`);
    for (const line of example) out.push(`/// ${xml(line)}`);
    out.push(`/// </code>`);
  }
  out.push(`/// </remarks>`);
  shape.slots.forEach((slot, i) => {
    out.push(`/// <param name="${params.slots[i]}">${xml(slotHelp(slot))}</param>`);
  });
  if (shape.rest) {
    out.push(`/// <param name="${params.rest}">Any number more.</param>`);
  }
  const type = returnTypeOf(builtin);
  if (type) {
    out.push(`/// <returns>${xml(returnsText(builtin, type, "\u0000")).replace("\u0000", `<c>${xml(RETURN_TYPES[type].dotnet)}</c>`)}</returns>`);
    out.push(`/// <exception cref="BioLangException">The call failed, or (kind ReturnTypeError) gave a value of another type.</exception>`);
    out.push(`public ${RETURN_TYPES[type].dotnet} ${method}(${declared.join(", ")}) =>`);
    out.push(`    ReturnType.${RETURN_TYPES[type].helper}(${JSON.stringify(builtin.name)}, ${body});`);
  } else {
    out.push(`/// <returns>The value${builtin.returnType ? ` (${xml(oneLine(builtin.returnType))})` : ""}, in the wire format.</returns>`);
    out.push(`public JsonNode? ${method}(${declared.join(", ")}) =>`);
    out.push(`    ${body};`);
  }
  out.push(``);
  return out.map((line) => (line ? `${indent}${line}` : line));
}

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
    `// Also, for compatibility, the functions of the apis package that were`,
    `// builtins before 1.10, under their plain names (NcbiGene calls "ncbi_gene"`,
    `// by name; the engine loads the package on first use), unless a builtin of`,
    `// that name is still here. The documented form is session.Apis.NcbiGene`,
    `// (Packages.g.cs).`,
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
    out.push(...dotnetMember(builtin, names.get(builtin.name), "    ", ""));
  }
  out.push(`}`, ``);
  return { text: out.join("\n"), names };
}

/**
 * The bundled packages' functions: a property of Session per package
 * (session.Apis), whose class has one typed method per function.
 */
function dotnetPackages(groups, builtinNames) {
  const accessors = packageAccessors(groups, pascal, new Set([...CSHARP_MEMBERS, ...builtinNames.values()]));
  const out = [
    `// <auto-generated>`,
    `// Generated by scripts/generate-sdk-methods.mjs from the bundled packages'`,
    `// metadata (desktop/src/generated/package-metadata.json); do not edit.`,
    `// Regenerate with: ${COMMAND}`,
    `//`,
    `// One property of Session per bundled package (session.Apis), and on it one`,
    `// method per function of the package: session.Apis.NcbiGene("TP53") is`,
    `// ncbi_gene("TP53") after import "apis". On first use in a session the`,
    `// property's methods run import "apis" as __bl_apis, once, then call`,
    `// "__bl_apis.ncbi_gene" by name; the private name keeps the session's own`,
    `// variables apart. A new session imports again when it first needs to.`,
    `// Names, parameters and returns are as in Builtins.g.cs: the function's name`,
    `// in PascalCase; a parameter with a default (max = 10) is optional, and null`,
    `// leaves it to the default; where the package's help names one type, the`,
    `// method returns it. A property whose name Session already has gets`,
    `// "Package" added, and a method whose name the class has gets "Function".`,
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
  const names = new Map();
  groups.forEach(([packageName, functions], index) => {
    const accessor = accessors.get(packageName);
    const type = `${pascal(packageName)}Package`;
    if ([...builtinNames.values()].includes(type) || CSHARP_MEMBERS.has(type)) {
      throw new Error(`.NET: the class ${type} would have a builtin method's name`);
    }
    const methods = methodNames(functions, pascal, new Set([...CSHARP_MEMBERS, type, "Update", "Version"]), "Function");
    for (const [key, value] of methods) names.set(key, `${accessor}.${value}`);
    const field = `_${camel(packageName)}Package`;
    if (index > 0) out.push(``);
    out.push(
      `    private ${type}? ${field};`,
      ``,
      `    /// <summary>The functions of the bundled package <c>${packageName}</c>, as methods: <c>session.${accessor}.${methods.get(functions[0].name)}(...)</c>.</summary>`,
      `    /// <remarks>The first call in this session imports the package as <c>${packageAlias(packageName)}</c>.</remarks>`,
      `    public ${type} ${accessor} => ${field} ??= new ${type}(this);`,
      ``,
      `    /// <summary>The functions of the bundled package <c>${packageName}</c>; <see cref="${accessor}"/> gives it.</summary>`,
      `    public sealed class ${type}`,
      `    {`,
      `        private readonly Session _session;`,
      ``,
      `        internal ${type}(Session session) => _session = session;`,
      ``,
    );
    for (const builtin of functions) {
      out.push(...dotnetMember(builtin, methods.get(builtin.name), "        ", `_session.Imported(${JSON.stringify(packageName)}).`));
    }
    const quoted = JSON.stringify(packageName);
    out.push(
      `        /// <summary>${xml(UPDATE_HELP(packageName))}</summary>`,
      `        /// <remarks>BioLang: <c>package_update(${xml(quoted)}, version?)</c></remarks>`,
      `        /// <param name="version">${xml(VERSION_ARGUMENT)}</param>`,
      `        public JsonObject Update(string? version = null) =>`,
      `            ReturnType.Record("package_update", _session.InvokeBuiltin("package_update", 1, [${quoted}, version]));`,
      ``,
      `        /// <summary>${xml(VERSION_HELP(packageName))}</summary>`,
      `        /// <remarks>BioLang: <c>package_version(${xml(quoted)})</c></remarks>`,
      `        public JsonObject Version() =>`,
      `            ReturnType.Record("package_version", _session.InvokeBuiltin("package_version", 1, [${quoted}]));`,
      ``,
    );
    out[out.length - 1] = `    }`;
  });
  out.push(`}`, ``);
  return { text: out.join("\n"), names };
}

function dotnetCases(builtins, names, used) {
  const out = [
    `// <auto-generated>`,
    `// Generated by scripts/generate-sdk-methods.mjs; do not edit.`,
    `// Regenerate with: ${COMMAND}`,
    `// The generated methods for the builtins sdk/conformance/cases.json calls,`,
    `// so Program.cs can run each call step through them as well as through Call;`,
    `// a bundled package's function under the name the case calls it by`,
    `// (__bl_apis.ncbi_gene), through its package's method (s.Apis.NcbiGene).`,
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
  for (const builtin of builtins.filter((b) => used.has(callName(b)))) {
    const shape = slotsOf(builtin);
    const args = shape.slots.map((slot, i) => (slot.required ? `a[${i}]` : `a.Length > ${i} ? a[${i}] : null`));
    if (shape.rest) args.push(`a[${shape.slots.length}..]`);
    const maximum = shape.rest ? -1 : shape.slots.length;
    // A typed method's value goes back to the wire format to be compared.
    const invoked = `s.${names.get(builtin.name)}(${args.join(", ")})`;
    const call = returnTypeOf(builtin) ? `Wire.From(${invoked})` : invoked;
    out.push(`        [${JSON.stringify(callName(builtin))}] = (${builtin.arity.minimum}, ${maximum}, (s, a) => ${call}),`);
  }
  out.push(`    };`, `}`, ``);
  return out.join("\n");
}

// ---------------------------------------------------------------------------
// Go

/**
 * One typed method. `receiver` is the method's receiver ("s *Session"), and
 * `invoke(names)` the call it returns: for a builtin, s.Call with its name.
 */
function goMember(builtin, method, receiver, invoke) {
  const out = [];
  const shape = slotsOf(builtin);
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
  let args;
  if (!tail) args = requiredNames.length ? `, ${requiredNames.join(", ")}` : "";
  else if (!requiredNames.length) args = `, ${tail}...`;
  else args = `, append([]any{${requiredNames.join(", ")}}, ${tail}...)...`;
  const call = invoke(args);
  const summary = summaryOf(builtin);
  out.push(`// ${method} calls the BioLang ${kindOf(builtin)} ${builtin.name}.${summary ? ` ${summary}` : ""}`);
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
    out.push(`func (${receiver}) ${method}(${declared.join(", ")}) (${RETURN_TYPES[type].go}, error) {`);
    out.push(`\treturn as${RETURN_TYPES[type].helper}(${JSON.stringify(builtin.name)})(${call})`);
  } else {
    out.push(`func (${receiver}) ${method}(${declared.join(", ")}) (any, error) {`);
    out.push(`\treturn ${call}`);
  }
  out.push(`}`, ``);
  return out;
}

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
    `// Also, for compatibility, the functions of the apis package that were`,
    `// builtins before 1.10, under their plain names (NcbiGene calls "ncbi_gene"`,
    `// by name; the engine loads the package on first use), unless a builtin of`,
    `// that name is still here. The documented form is s.Apis().NcbiGene`,
    `// (packages_gen.go).`,
    ``,
    `package biolang`,
    ``,
  ];
  for (const builtin of builtins) {
    out.push(...goMember(builtin, names.get(builtin.name), "s *Session", (args) => `s.Call(${JSON.stringify(builtin.name)}${args})`));
  }
  return { text: out.join("\n"), names };
}

/**
 * The bundled packages' functions: a method of Session per package
 * (s.Apis()), giving a value with one typed method per function.
 */
function goPackages(groups, builtinNames) {
  const accessors = packageAccessors(groups, pascal, new Set([...GO_MEMBERS, ...builtinNames.values()]));
  const out = [
    `// Code generated by scripts/generate-sdk-methods.mjs from the bundled packages' metadata. DO NOT EDIT.`,
    ``,
    `// Regenerate with: ${COMMAND}`,
    `//`,
    `// One method of Session per bundled package (s.Apis()), and on what it`,
    `// gives one method per function of the package: s.Apis().NcbiGene("TP53")`,
    `// is ncbi_gene("TP53") after import "apis". On first use in a session the`,
    `// methods run import "apis" as __bl_apis, once, then call`,
    `// "__bl_apis.ncbi_gene" by name; the private name keeps the session's own`,
    `// variables apart. A new session imports again when it first needs to.`,
    `// Names, parameters and returns are as in builtins_gen.go: the function's`,
    `// name in CamelCase; parameters with a default (max = 10) are the optional`,
    `// ...any; where the package's help names one type, the method returns it.`,
    `// An accessor whose name Session already has gets "Package" added, and a`,
    `// method whose name go vet reserves gets "Function".`,
    ``,
    `package biolang`,
    ``,
  ];
  const names = new Map();
  for (const [packageName, functions] of groups) {
    const accessor = accessors.get(packageName);
    const type = `${pascal(packageName)}Package`;
    const methods = methodNames(functions, pascal, new Set([...GO_MEMBERS, "Update", "Version"]), "Function");
    for (const [key, value] of methods) names.set(key, `${accessor}().${value}`);
    out.push(
      `// ${type} has the functions of the bundled package ${packageName} as methods;`,
      `// Session.${accessor} gives it.`,
      `type ${type} struct{ s *Session }`,
      ``,
      `// ${accessor} gives the functions of the bundled package ${packageName}, as`,
      `// methods: s.${accessor}().${methods.get(functions[0].name)}(...). The first call in this session imports`,
      `// the package as ${packageAlias(packageName)}.`,
      `func (s *Session) ${accessor}() ${type} { return ${type}{s} }`,
      ``,
    );
    for (const builtin of functions) {
      out.push(...goMember(builtin, methods.get(builtin.name), `p ${type}`,
        (args) => `p.s.callPackage(${JSON.stringify(packageName)}, ${JSON.stringify(builtin.function)}${args})`));
    }
    const quoted = JSON.stringify(packageName);
    out.push(
      `// Update: ${UPDATE_HELP(packageName)}`,
      `// version: ${VERSION_ARGUMENT}`,
      `//`,
      `// BioLang: package_update(${quoted}, version?)`,
      `func (p ${type}) Update(version ...string) (map[string]any, error) {`,
      `\targs := []any{${quoted}}`,
      `\tfor _, v := range version {`,
      `\t\targs = append(args, v)`,
      `\t}`,
      `\treturn asRecord("package_update")(p.s.Call("package_update", args...))`,
      `}`,
      ``,
      `// Version: ${VERSION_HELP(packageName)}`,
      `//`,
      `// BioLang: package_version(${quoted})`,
      `func (p ${type}) Version() (map[string]any, error) {`,
      `\treturn asRecord("package_version")(p.s.Call("package_version", ${quoted}))`,
      `}`,
      ``,
    );
  }
  return { text: out.join("\n"), names };
}

function goCases(builtins, names, used) {
  const out = [
    `// Code generated by scripts/generate-sdk-methods.mjs. DO NOT EDIT.`,
    ``,
    `// Regenerate with: ${COMMAND}`,
    `// The generated methods for the builtins sdk/conformance/cases.json calls,`,
    `// so TestConformance can run each call step through them as well as Call;`,
    `// a bundled package's function under the name the case calls it by`,
    `// (__bl_apis.ncbi_gene), through its package's method (s.Apis().NcbiGene).`,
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
  for (const builtin of builtins.filter((b) => used.has(callName(b)))) {
    const shape = slotsOf(builtin);
    const required = shape.slots.filter((slot) => slot.required).length;
    const tail = shape.rest || required < shape.slots.length;
    const args = Array.from({ length: required }, (_, i) => `a[${i}]`);
    if (tail) args.push(`a[${required}:]...`);
    const maximum = shape.rest ? -1 : shape.slots.length;
    // One field a line, so gofmt has nothing to align.
    out.push(
      `\t${JSON.stringify(callName(builtin))}: {`,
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
function dartTypedHelpers(builtins, shown = "$name") {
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
    `        'ReturnTypeError', '${shown} returned \${_typeName(value)}, not $type');`,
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

/** _invoke and _invokeRest, which the methods call through, as far as they are used. */
function dartInvokeHelpers(builtins) {
  const typed = builtins.some(returnTypeOf);
  const out = [];
  if (typed || builtins.some((b) => !slotsOf(b).rest)) {
    out.push(
      `Object? _invoke(`,
      `    Session session, String name, int required, List<Object?> arguments) {`,
      `  var count = arguments.length;`,
      `  while (count > required && arguments[count - 1] == null) {`,
      `    count--;`,
      `  }`,
      `  return session.call(name, arguments.sublist(0, count));`,
      `}`,
      ``,
    );
  }
  if (typed || builtins.some((b) => slotsOf(b).rest)) {
    out.push(
      `Object? _invokeRest(Session session, String name, List<Object?> arguments) =>`,
      `    session.call(name, arguments);`,
      ``,
    );
  }
  return out;
}

/**
 * One typed method, as lines indented two spaces. `session` is the Session
 * expression the method calls through: `this` in the extension on Session.
 */
function dartMember(builtin, method, session) {
  const reserved = new Set([...DART_KEYWORDS, ...DART_MEMBERS]);
  const out = [];
  const shape = slotsOf(builtin);
  const params = parameterNames(shape, camel, reserved);
  const requiredCount = shape.slots.filter((slot) => slot.required).length;
  const required = params.slots.slice(0, requiredCount);
  const optional = params.slots.slice(requiredCount);
  const summary = summaryOf(builtin);
  out.push(`  /// ${summary ? markdown(summary) : `Calls the BioLang ${kindOf(builtin)} \`${builtin.name}\`.`}`);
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
  const name = JSON.stringify(callName(builtin)).replace(/^"|"$/g, "'");
  const type = returnTypeOf(builtin);
  let invoke;
  if (type) {
    // Typed: the helper calls the builtin and checks the value's type.
    invoke = `_${RETURN_TYPES[type].helper.toLowerCase()}(${session}, ${name}, ${shape.rest ? "null" : requiredCount}, `;
  } else {
    invoke = shape.rest
      ? `_invokeRest(${session}, ${name}, `
      : `_invoke(${session}, ${name}, ${requiredCount}, `;
  }
  if (type) {
    out.push(`  ///`, `  /// ${markdown(returnsText(builtin, type, "\u0000")).replace("\u0000", `\`${RETURN_TYPES[type].dart}\``)} Throws a [BioLangException] of kind \`ReturnTypeError\` for a value of another type.`);
  }
  const items = shape.rest ? [...params.slots, `...${params.rest}`] : params.slots;
  out.push(...dartMethod(`${type ? RETURN_TYPES[type].dart : "Object?"} ${method}`, required, optional, shape.rest ? params.rest : null, invoke, items));
  out.push(``);
  return out;
}

function dart(builtins) {
  const names = methodNames(builtins, camel, new Set([...DART_RESERVED, ...DART_MEMBERS, ...DART_TYPES]));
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
    `// Also, for compatibility, the functions of the apis package that were`,
    `// builtins before 1.10, under their plain names (ncbiGene calls`,
    `// 'ncbi_gene' by name; the engine loads the package on first use), unless a`,
    `// builtin of that name is still here. The documented form is`,
    `// session.apis.ncbiGene (packages.g.dart).`,
    ``,
    `import 'session.dart';`,
    `import 'values.dart';`,
    ``,
    ...dartInvokeHelpers(builtins),
    ...dartTypedHelpers(builtins),
    `/// Every BioLang builtin as a method of [Session]: \`session.gcContent(dna)\``,
    `/// is \`session.call('gc_content', [dna])\`.`,
    `extension SessionBuiltins on Session {`,
  ];
  for (const builtin of builtins) {
    out.push(...dartMember(builtin, names.get(builtin.name), "this"));
  }
  out[out.length - 1] = `}`;
  out.push(``);
  return { text: out.join("\n"), names };
}

/**
 * The bundled packages' functions: a getter on Session per package
 * (session.apis), whose class has one typed method per function.
 */
function dartPackages(groups, builtinNames) {
  const accessors = packageAccessors(groups, camel,
    new Set([...DART_RESERVED, ...DART_MEMBERS, ...DART_TYPES, ...builtinNames.values()]));
  const functions = groups.flatMap(([, list]) => list);
  const out = [
    `// Generated by scripts/generate-sdk-methods.mjs from the bundled packages'`,
    `// metadata (desktop/src/generated/package-metadata.json); do not edit.`,
    `// Regenerate with: ${COMMAND}`,
    `//`,
    `// One getter on Session per bundled package (session.apis), and on what it`,
    `// gives one method per function of the package: session.apis.ncbiGene('TP53')`,
    `// is ncbi_gene("TP53") after import "apis". On first use in a session the`,
    `// methods run import "apis" as __bl_apis, once, then call`,
    `// '__bl_apis.ncbi_gene' by name; the private name keeps the session's own`,
    `// variables apart. A new session imports again when it first needs to.`,
    `// Names, parameters and returns are as in builtins.g.dart: the function's`,
    `// name in lowerCamelCase; a parameter with a default (max = 10) is optional`,
    `// positional, and null leaves it to the default; where the package's help`,
    `// names one type, the method returns it. A getter whose name Session, a`,
    `// builtin method or Object has gets "Package" added, and a method whose`,
    `// name the class has gets "Function".`,
    ``,
    `import 'session.dart';`,
    ...(functions.some(returnTypeOf) ? [`import 'values.dart';`] : []),
    ``,
    `/// [session], once it has imported [package] as __bl_[package]; the`,
    `/// session keeps track, as it does for [Session.use].`,
    `Session _withPackage(Session session, String package) {`,
    `  session.use(package).load();`,
    `  return session;`,
    `}`,
    ``,
    ...dartInvokeHelpers(functions),
    // A type error names the function as help does: apis.ncbi_gene.
    ...dartTypedHelpers(functions, "\${name.replaceFirst('__bl_', '')}"),
    `/// The bundled packages' functions, as methods of [Session].`,
    `extension SessionPackages on Session {`,
  ];
  const names = new Map();
  const classes = [];
  for (const [packageName, list] of groups) {
    const accessor = accessors.get(packageName);
    const type = `${pascal(packageName)}Package`;
    const methods = methodNames(list, camel, new Set([...DART_RESERVED, ...DART_MEMBERS, ...DART_TYPES, "update", "version"]), "Function");
    for (const [key, value] of methods) names.set(key, `${accessor}.${value}`);
    out.push(
      `  /// The functions of the bundled package \`${packageName}\`, as methods:`,
      `  /// \`session.${accessor}.${methods.get(list[0].name)}(...)\`. The first call in this session`,
      `  /// imports the package as \`${packageAlias(packageName)}\`.`,
      `  ${type} get ${accessor} => ${type}._(this);`,
    );
    classes.push(
      ``,
      `/// The functions of the bundled package \`${packageName}\`; [SessionPackages.${accessor}]`,
      `/// gives it.`,
      `class ${type} {`,
      `  ${type}._(this._session);`,
      ``,
      `  final Session _session;`,
      ``,
      `  /// The session, once it has imported the package.`,
      `  Session get _ready => _withPackage(_session, '${packageName}');`,
      ``,
    );
    for (const builtin of list) {
      classes.push(...dartMember(builtin, methods.get(builtin.name), "_ready"));
    }
    classes.push(
      `  /// ${UPDATE_HELP(packageName)}`,
      `  ///`,
      `  /// [version]: ${VERSION_ARGUMENT} BioLang: \`package_update("${packageName}", version?)\`.`,
      `  Map<String, Object?> update([String? version]) => Map<String, Object?>.from(`,
      `      _session.call('package_update', ['${packageName}', if (version != null) version]) as Map);`,
      ``,
      `  /// ${VERSION_HELP(packageName)}`,
      `  ///`,
      `  /// BioLang: \`package_version("${packageName}")\`.`,
      `  Map<String, Object?> version() => Map<String, Object?>.from(`,
      `      _session.call('package_version', ['${packageName}']) as Map);`,
      ``,
    );
    classes[classes.length - 1] = `}`;
  }
  out.push(`}`, ...classes, ``);
  return { text: out.join("\n"), names };
}

function dartCases(builtins, names, used) {
  const out = [
    `// Generated by scripts/generate-sdk-methods.mjs; do not edit.`,
    `// Regenerate with: ${COMMAND}`,
    `// The generated methods for the builtins sdk/conformance/cases.json calls,`,
    `// so conformance_test.dart can run each call step through them as well as`,
    `// through call; a bundled package's function under the name the case calls`,
    `// it by (__bl_apis.ncbi_gene), through its package's method`,
    `// (s.apis.ncbiGene).`,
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
  for (const builtin of builtins.filter((b) => used.has(callName(b)))) {
    const shape = slotsOf(builtin);
    const args = shape.slots.map((slot, i) => (slot.required ? `a[${i}]` : `_at(a, ${i})`));
    if (shape.rest) args.push(`a.sublist(${shape.slots.length})`);
    const maximum = shape.rest ? -1 : shape.slots.length;
    const method = `(s, a) => s.${names.get(builtin.name)}(${args.join(", ")})`;
    const key = callName(builtin);
    const line = `  '${key}': (${builtin.arity.minimum}, ${maximum}, ${method}),`;
    if (line.length <= 80) out.push(line);
    else out.push(`  '${key}': (`, `    ${builtin.arity.minimum},`, `    ${maximum},`, `    ${method}`, `  ),`);
  }
  out.push(`};`, ``);
  return out.join("\n");
}

// ---------------------------------------------------------------------------
// React Native (TypeScript)

/** Text safe inside a JSDoc comment. */
const jsdoc = (text) => text.replace(/\*\//g, "*\\/");

/** One method's declaration in an interface, with its help, as lines indented two spaces. */
function reactNativeMember(builtin, method) {
  const out = [];
  const shape = slotsOf(builtin);
  const params = parameterNames(shape, camel, JS_KEYWORDS);
  const summary = summaryOf(builtin);
  out.push(`  /**`);
  out.push(`   * ${jsdoc(summary ?? `Calls the BioLang ${kindOf(builtin)} \`${builtin.name}\`.`)}`);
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
  return out;
}

/** [method, name called, required arguments, most or -1] for one builtin or function. */
function reactNativeRow(builtin, method) {
  const shape = slotsOf(builtin);
  const required = shape.slots.filter((slot) => slot.required).length;
  return `[${JSON.stringify(method)}, ${JSON.stringify(baseName(builtin))}, ${required}, ${shape.rest ? -1 : shape.slots.length}]`;
}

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
    `// Also, for compatibility, the functions of the apis package that were`,
    `// builtins before 1.10, under their plain names (ncbiGene calls 'ncbi_gene'`,
    `// by name; the engine loads the package on first use), unless a builtin of`,
    `// that name is still here. The documented form is bl.apis.ncbiGene`,
    `// (packages.g.ts).`,
    ``,
    `import type { BioJsValue } from './values';`,
    ``,
    `/** Every BioLang builtin as a method: \`bl.gcContent(seq)\` is \`bl.callValue('gc_content', [seq])\`. */`,
    `export interface BioLangBuiltins {`,
  ];
  const table = [];
  for (const builtin of builtins) {
    const method = names.get(builtin.name);
    out.push(...reactNativeMember(builtin, method));
    table.push(`  ${reactNativeRow(builtin, method)},`);
  }
  out.push(`}`, ``);
  out.push(`/** [method, builtin, required arguments, most arguments or -1 for any number]. */`);
  out.push(`export const BUILTIN_METHODS: ReadonlyArray<readonly [string, string, number, number]> = [`);
  out.push(...table);
  out.push(`];`, ``);
  return { text: out.join("\n"), names };
}

/**
 * The bundled packages' functions: a property of the BioLang class per
 * package (bl.apis), whose object has one method per function.
 */
function reactNativePackages(groups, builtinNames) {
  const accessors = packageAccessors(groups, camel, new Set([...RN_MEMBERS, ...builtinNames.values()]));
  const out = [
    `// Generated by scripts/generate-sdk-methods.mjs from the bundled packages'`,
    `// metadata (desktop/src/generated/package-metadata.json); do not edit.`,
    `// Regenerate with: ${COMMAND}`,
    `//`,
    `// One property of the BioLang class per bundled package (bl.apis), and on it`,
    `// one method per function of the package: bl.apis.ncbiGene('TP53') is`,
    `// ncbi_gene("TP53") after import "apis" (src/session.ts adds them from`,
    `// PACKAGE_METHODS). On first use in a session the methods run`,
    `// import "apis" as __bl_apis, once, then call '__bl_apis.ncbi_gene' by name;`,
    `// the private name keeps the session's own variables apart. A new session`,
    `// imports again when it first needs to. Names and parameters are as in`,
    `// builtins.g.ts: the function's name in lowerCamelCase; a parameter with a`,
    `// default (max = 10) is optional, and left undefined it keeps the default.`,
    `// A property whose name the class, a builtin method or Object has gets`,
    `// "Package" added, and a method whose name Object has gets "Function".`,
    ``,
    `import type { BioJsValue } from './values';`,
    ``,
  ];
  const names = new Map();
  const accessorLines = [];
  const table = [];
  for (const [packageName, functions] of groups) {
    const accessor = accessors.get(packageName);
    const type = `${pascal(packageName)}Package`;
    const methods = methodNames(functions, camel, new Set([...RN_MEMBERS, "update", "version"]), "Function");
    for (const [key, value] of methods) names.set(key, `${accessor}.${value}`);
    out.push(`/** The functions of the bundled package \`${packageName}\`, as methods. */`);
    out.push(`export interface ${type} {`);
    const rows = [];
    for (const builtin of functions) {
      out.push(...reactNativeMember(builtin, methods.get(builtin.name)));
      rows.push(`    ${reactNativeRow(builtin, methods.get(builtin.name))},`);
    }
    out.push(
      `  /**`,
      `   * ${jsdoc(UPDATE_HELP(packageName))}`,
      `   *`,
      `   * BioLang: \`package_update("${packageName}", version?)\``,
      `   * @param version ${jsdoc(VERSION_ARGUMENT)}`,
      `   */`,
      `  update(version?: string): BioJsValue;`,
      `  /**`,
      `   * ${jsdoc(VERSION_HELP(packageName))}`,
      `   *`,
      `   * BioLang: \`package_version("${packageName}")\``,
      `   */`,
      `  version(): BioJsValue;`,
    );
    out.push(`}`, ``);
    accessorLines.push(
      `  /**`,
      `   * The functions of the bundled package \`${packageName}\`, as methods:`,
      `   * \`bl.${accessor}.${methods.get(functions[0].name)}(...)\`. The first call in this session imports`,
      `   * the package as \`${packageAlias(packageName)}\`.`,
      `   */`,
      `  readonly ${accessor}: ${type};`,
    );
    table.push(`  [${JSON.stringify(accessor)}, ${JSON.stringify(packageName)}, [`, ...rows, `  ]],`);
  }
  out.push(`/** The bundled packages, as properties of a session. */`);
  out.push(`export interface BioLangPackages {`, ...accessorLines, `}`, ``);
  out.push(`/**`);
  out.push(` * [property, package, its functions as [method, function, required`);
  out.push(` * arguments, most arguments or -1 for any number]].`);
  out.push(` */`);
  out.push(`export const PACKAGE_METHODS: ReadonlyArray<`);
  out.push(`  readonly [string, string, ReadonlyArray<readonly [string, string, number, number]>]`);
  out.push(`> = [`);
  out.push(...table);
  out.push(`];`, ``);
  return { text: out.join("\n"), names };
}

// ---------------------------------------------------------------------------

const metadata = JSON.parse(await readFile(metadataFile, "utf8"));
const packageMetadata = JSON.parse(await readFile(packageMetadataFile, "utf8"));
// The builtins, and the flat packages' functions under their plain names
// where no builtin has the name (kept for compatibility), as one list.
const flat = flatFunctions(packageMetadata, metadata.builtins);
const builtins = [...metadata.builtins, ...flat].sort((a, b) => (a.name < b.name ? -1 : a.name > b.name ? 1 : 0));
const functions = packageFunctions(packageMetadata);
const groups = [...new Set(functions.map((f) => f.package))]
  .map((name) => [name, functions.filter((f) => f.package === name)]);
const cases = JSON.parse(await readFile(casesFile, "utf8"));
const known = new Set([...builtins, ...functions].map(callName));
const used = new Set();
for (const testCase of cases.cases) {
  for (const step of testCase.steps) {
    if (step.call && known.has(step.call)) used.add(step.call);
  }
}

const net = dotnet(builtins);
const netPackages = dotnetPackages(groups, net.names);
const golang = go(builtins);
const goPackaged = goPackages(groups, golang.names);
const dartLang = dart(builtins);
const dartPackaged = dartPackages(groups, dartLang.names);
const rn = reactNative(builtins);
const rnPackages = reactNativePackages(groups, rn.names);
const all = [...builtins, ...functions];
const merged = (a, b) => new Map([...a.names, ...b.names]);
const files = [
  [outputs.dotnet, net.text],
  [outputs.dotnetPackages, netPackages.text],
  [outputs.dotnetCases, dotnetCases(all, merged(net, netPackages), used)],
  [outputs.go, golang.text],
  [outputs.goPackages, goPackaged.text],
  [outputs.goCases, goCases(all, merged(golang, goPackaged), used)],
  [outputs.dart, dartLang.text],
  [outputs.dartPackages, dartPackaged.text],
  [outputs.dartCases, dartCases(all, merged(dartLang, dartPackaged), used)],
  [outputs.reactNative, rn.text],
  [outputs.reactNativePackages, rnPackages.text],
];
for (const [file, text] of files) {
  await writeFile(file, text, "utf8");
}
console.log(`${builtins.length - flat.length} builtins, ${flat.length} flat package functions, ${functions.length} package functions (${groups.map(([name, list]) => `${name}: ${list.length}`).join(", ")}): ${files.map(([file]) => path.relative(root, file).replace(/\\/g, "/")).join(", ")}`);
// Name the renamed ones, so a new collision is seen when it appears.
for (const [language, names, packaged, convert] of [
  [".NET", net.names, netPackages.names, pascal],
  ["Go", golang.names, goPackaged.names, pascal],
  ["Dart", dartLang.names, dartPackaged.names, camel],
  ["React Native", rn.names, rnPackages.names, camel],
]) {
  const renamed = builtins
    .filter((b) => names.get(b.name) !== convert(b.name))
    .map((b) => `${b.name} -> ${names.get(b.name)}`);
  const renamedFunctions = functions
    .filter((f) => packaged.get(f.name).split(/\(\)\.|\./).pop() !== convert(f.function)
      || !packaged.get(f.name).startsWith(convert(f.package)))
    .map((f) => `${f.name} -> ${packaged.get(f.name)}`);
  console.log(`${language}: ${renamed.length ? renamed.join(", ") : "nothing renamed"}; packages: ${renamedFunctions.length ? renamedFunctions.join(", ") : "nothing renamed"}`);
}
