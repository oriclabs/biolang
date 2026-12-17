/**
 * What a builtin's entry in builtin-metadata.json says of its parameters and
 * its result, for the generators of the SDK methods and of the Python stubs.
 * Also the functions of the bundled packages (PACKAGES), in the same shape,
 * so the same generators write a typed method for each.
 */

export const isIdentifier = (name) => /^[A-Za-z_][A-Za-z0-9_]*$/.test(name);

// ---------------------------------------------------------------------------
// Parameters, from the signature, reconciled with the runtime's arity

/** The text between the signature's outer parentheses, split at top-level commas. */
export function signatureParameters(signature) {
  const open = signature.indexOf("(");
  if (open < 0) return [];
  const parts = [];
  let depth = 0;
  let quote = null;
  let current = "";
  for (let i = open + 1; i < signature.length; i++) {
    const c = signature[i];
    if (quote) {
      if (c === quote) quote = null;
      current += c;
      continue;
    }
    if (c === '"' || c === "'") {
      quote = c;
      current += c;
      continue;
    }
    if (c === "(" || c === "{" || c === "[") depth++;
    if (c === ")" || c === "}" || c === "]") {
      if (depth === 0) break;
      depth--;
    }
    if (c === "," && depth === 0) {
      parts.push(current.trim());
      current = "";
      continue;
    }
    current += c;
  }
  if (current.trim()) parts.push(current.trim());
  return parts;
}

/** What one parameter's text says: its name, and whether it is optional, a record or the rest. */
function describeParameter(text) {
  const parameter = { text, record: false, variadic: false, base: "", first: "" };
  if (text.startsWith("{")) {
    parameter.record = true;
    parameter.base = "options";
    parameter.first = "options";
    return parameter;
  }
  let body = text.replace(/^\[(.*)\]$/, "$1");
  if (body.includes("...")) {
    parameter.variadic = true;
    body = body.replace(/\.\.\./g, "");
  }
  body = body.split("=")[0].replace(/\?/g, "").trim();
  const names = body.split("|").map((name) => name.trim()).filter(isIdentifier);
  // "list|args..." is one list or the values themselves: the fixed slot is
  // the list, the rest are the args.
  parameter.first = names[0] ?? "";
  parameter.base = parameter.variadic ? (names.at(-1) ?? "") : names.join("_or_");
  return parameter;
}

/**
 * The slots a method has: `required` ones, then optional ones, then for an
 * unbounded builtin a rest parameter. The runtime's arity decides how many;
 * the signature only names them, since it is written by hand and sometimes
 * lists fewer or more.
 */
export function slotsOf(builtin) {
  const { kind, minimum } = builtin.arity;
  const fixed = kind === "atLeast" ? minimum : builtin.arity.maximum;
  const parsed = signatureParameters(builtin.signature).map(describeParameter);
  const variadicAt = parsed.findIndex((parameter) => parameter.variadic);
  const slots = [];
  for (let i = 0; i < fixed; i++) {
    const parameter = parsed[i];
    let base;
    let text = parameter?.text ?? null;
    if (!parameter) base = "";
    else if (parameter.variadic) {
      // A fixed slot the signature writes as variadic: "list|args..." is the
      // list, "values..." the first value.
      text = null;
      const k = i - variadicAt;
      if (k === 0) base = parameter.first;
      else base = parameter.base ? `${parameter.base}${k + 1}` : "";
    } else base = parameter.base;
    slots.push({ base, text, record: parameter?.record ?? false, required: i < minimum });
  }
  // Past the parsed ones, after a variadic one: more of the same.
  for (let i = parsed.length; i < fixed; i++) {
    if (variadicAt >= 0 && parsed[variadicAt].base && !slots[i].base) {
      slots[i].base = `${parsed[variadicAt].base}${i - variadicAt + 1}`;
    }
  }
  let rest = null;
  if (kind === "atLeast") {
    const variadic = variadicAt >= 0 ? parsed[variadicAt] : null;
    // When fixed slots already took the variadic's name (select(table,
    // cols...) needs one column), the rest are "more".
    const taken = variadic && variadicAt < fixed && variadic.first === variadic.base;
    rest = {
      base: taken ? "more" : variadic?.base || "rest",
      text: variadic?.text ?? null,
    };
  }
  return { slots, rest };
}

/** Parameter names in one language: from the base, unique, not reserved. */
export function parameterNames(shape, convert, reserved) {
  const taken = new Set();
  const name = (base, index) => {
    let candidate = base ? convert(base) : "";
    if (candidate && reserved.has(candidate)) candidate += "Arg";
    if (!candidate || !isIdentifier(candidate) || taken.has(candidate)) candidate = `arg${index + 1}`;
    while (taken.has(candidate) || reserved.has(candidate)) candidate += "_";
    taken.add(candidate);
    return candidate;
  };
  const slots = shape.slots.map((slot, i) => name(slot.base, i));
  const rest = shape.rest ? name(shape.rest.base, shape.slots.length) : null;
  return { slots, rest };
}

// ---------------------------------------------------------------------------
// Return types

/**
 * What a method returns for each BioLang type it can promise, and the helper
 * that checks the value. Any other type, and a builtin whose type is not
 * known for certain, keeps the untyped return (JsonNode?, any, Object?).
 */
export const RETURN_TYPES = {
  Float: { dotnet: "double", go: "float64", dart: "double", helper: "Float" },
  Int: { dotnet: "long", go: "int64", dart: "int", helper: "Int" },
  Bool: { dotnet: "bool", go: "bool", dart: "bool", helper: "Bool" },
  Str: { dotnet: "string", go: "string", dart: "String", helper: "Str" },
  DNA: { dotnet: "Dna", go: "DNA", dart: "Dna", helper: "DNA" },
  RNA: { dotnet: "Rna", go: "RNA", dart: "Rna", helper: "RNA" },
  Protein: { dotnet: "Protein", go: "Protein", dart: "Protein", helper: "Protein" },
  List: { dotnet: "JsonArray", go: "[]any", dart: "List<Object?>", helper: "List" },
  Table: { dotnet: "Table", go: "Table", dart: "BlTable", helper: "Table" },
  Record: { dotnet: "JsonObject", go: "map[string]any", dart: "Map<String, Object?>", helper: "Record" },
};

/**
 * Builtins whose metadata names one type but that return another for some
 * arguments (found by calling each typed builtin with a spread of values):
 * their methods stay untyped until the metadata says so.
 */
const UNTYPED = new Map(Object.entries({
  bp: "a number gives an Int",
  kb: "a number gives an Int",
  mb: "a number gives an Int",
  gb: "a number gives an Int",
  classify_variants: "a list gives a List",
  collect: "a table gives a Table",
  count_by: "a list gives a List",
  head: "a table gives a Table",
  icd_match: "a list gives a List",
  reverse: "a table gives a Table, a Str a Str",
  sample: "a table gives a Table",
  sort_by: "a table gives a Table",
  summary: "a table gives a Table",
  tail: "a table gives a Table",
  take: "a table gives a Table",
}));

/**
 * One type's name from a return type as the metadata writes it, or null.
 * A field list or element type (Record{chi2, p_value}, List[Str]) and a
 * closing note in parentheses (Int (count)) are dropped; a union (Str|Nil),
 * "or", "Any", "Value" and anything else give null.
 */
function returnTypeName(text) {
  if (!text) return null;
  const name = text.trim()
    .replace(/\s*\([^()]*\)$/, "")
    .replace(/^(Record|Table)\{[^{}]*\}$/, "$1")
    .replace(/^List\[[^[\]]*\]$/, "List");
  return Object.hasOwn(RETURN_TYPES, name) ? name : null;
}

/**
 * The BioLang type a builtin's method promises, or null. The metadata's
 * returnType counts only when the signature's own "→ type" names the same
 * one and the builtin is not in UNTYPED, so a type written in one place
 * only, or a guess, leaves the method untyped.
 */
export function returnTypeOf(builtin) {
  if (UNTYPED.has(builtin.name)) return null;
  const declared = returnTypeName(builtin.returnType);
  const arrow = builtin.signature.match(/(?:→|->)\s*(.*)$/);
  if (!declared || !arrow || returnTypeName(arrow[1]) !== declared) return null;
  return declared;
}

// ---------------------------------------------------------------------------
// Bundled packages

/**
 * The packages whose functions get typed methods in the SDKs: `apis` (the
 * database clients). Each is bundled into every engine build
 * (crates/bl-embed/build.rs), so an SDK session can import it without
 * `bl install`. Add one here to give another bundled package methods.
 *
 * `flat: true` also keeps a method under the function's plain name beside
 * the builtins (session.NcbiGene, bl.ncbi_gene), for the package's functions
 * that were builtins before 1.10: it calls "ncbi_gene" by name, which the
 * engine resolves by loading the package on first use. The accessor
 * (session.Apis.NcbiGene) is the documented form; the flat names stay for
 * compatibility. A builtin of the same name still in builtin-metadata.json
 * keeps its own method, and no flat one is written for it (flatFunctions).
 */
export const PACKAGES = [{ name: "apis", flat: true }];

/** The names of the PACKAGES. */
export const PACKAGE_NAMES = PACKAGES.map((p) => p.name);

/** The private name an SDK imports a package under: `import "apis" as __bl_apis`.
 * `_` is doubled and `-` written `_h`, as in every SDK (sdk/conformance/cases.json). */
export const packageAlias = (name) => `__bl_${name.replaceAll("_", "__").replaceAll("-", "_h")}`;

/**
 * Each exported function of the PACKAGES in desktop's package-metadata.json,
 * shaped like a builtin of builtin-metadata.json, sorted by package, then
 * name. `name` is "<package>.<function>", what help and errors show; `call`
 * is the name an SDK calls once it has imported the package under its
 * private alias ("__bl_apis.ncbi_gene"); `function` is the bare name the
 * method is named from. A parameter with a default is optional (`max = 10`
 * is `max?`), so the arity runs from the parameters without one to all of
 * them, and a `...rest` parameter takes any number more. A type annotation
 * (`x: Str`) is left out of the signature: the function checks its own
 * arguments.
 */
export function packageFunctions(packageMetadata, packages = PACKAGE_NAMES) {
  const entries = [];
  for (const packageName of packages) {
    const found = packageMetadata.packages.find((p) => p.name === packageName);
    if (!found) throw new Error(`package '${packageName}' is not in package-metadata.json`);
    if (!isIdentifier(packageName)) throw new Error(`package '${packageName}' has no identifier name`);
    for (const exported of [...found.exports].sort((a, b) => (a.name < b.name ? -1 : a.name > b.name ? 1 : 0))) {
      const parameters = signatureParameters(exported.signature).map((text) => {
        const rest = text.startsWith("...");
        const body = text.replace(/^\.\.\./, "");
        const equals = body.indexOf("=");
        const name = (equals >= 0 ? body.slice(0, equals) : body).split(":")[0].trim();
        const fallback = equals >= 0 ? body.slice(equals + 1).trim() : null;
        return { rest, name, fallback };
      });
      const fixed = parameters.filter((p) => !p.rest);
      const firstOptional = fixed.findIndex((p) => p.fallback !== null);
      if (firstOptional >= 0 && fixed.slice(firstOptional).some((p) => p.fallback === null)) {
        throw new Error(`${packageName}.${exported.name}: a parameter without a default follows one with a default`);
      }
      const minimum = fixed.filter((p) => p.fallback === null).length;
      const rest = parameters.some((p) => p.rest);
      const shown = parameters.map((p) => (p.rest ? `...${p.name}` : p.fallback === null ? p.name : `${p.name} = ${p.fallback}`));
      const returns = exported.signature.match(/\)\s*((?:->|→)\s*.*)$/)?.[1] ?? "";
      entries.push({
        name: `${packageName}.${exported.name}`,
        call: `${packageAlias(packageName)}.${exported.name}`,
        function: exported.name,
        package: packageName,
        signature: `${exported.name}(${shown.join(", ")})${returns ? ` ${returns}` : ""}`,
        summary: exported.summary,
        returnType: exported.returnType ?? null,
        example: null,
        arity: rest
          ? { kind: "atLeast", minimum, maximum: null }
          : { kind: minimum === fixed.length ? "exact" : "range", minimum, maximum: fixed.length },
      });
    }
  }
  return entries;
}

/**
 * The flat methods of the `flat` PACKAGES: each function, shaped like a
 * builtin of its plain name ("ncbi_gene", called by that name), for each
 * function no builtin in `builtins` has the name of (that builtin keeps its
 * own method). The summary says the accessor is the documented form.
 */
export function flatFunctions(packageMetadata, builtins) {
  const taken = new Set(builtins.map((b) => b.name));
  const flat = PACKAGES.filter((p) => p.flat).map((p) => p.name);
  return packageFunctions(packageMetadata, flat)
    .filter((f) => !taken.has(f.function))
    .map(({ call: _call, function: plain, package: from, name, summary, ...rest }) => ({
      ...rest,
      name: plain,
      flatOf: from,
      summary: `${summary ? `${summary} ` : ""}Kept for compatibility; the documented form is ${name}.`,
    }));
}
