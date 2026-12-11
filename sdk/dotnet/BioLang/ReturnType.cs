using System.Text.Json;
using System.Text.Json.Nodes;

namespace BioLang;

// The typed builtin methods (Builtins.g.cs) check their value through these:
// a value of another type throws BioLangException of kind ReturnTypeError,
// naming the builtin, the type it promised and the type it gave. The one
// conversion is an Int where a Float was promised (sum of Ints, say): it is
// widened to a double, exactly up to 2^53.
internal static class ReturnType
{
    public static double Float(string builtin, JsonNode? value)
    {
        if (Number(value) is { } number)
        {
            return number.GetDouble();
        }
        if (Tagged(value, "$float") is JsonValue text && text.TryGetValue<string>(out var special))
        {
            switch (special)
            {
                case "NaN": return double.NaN;
                case "Infinity": return double.PositiveInfinity;
                case "-Infinity": return double.NegativeInfinity;
            }
        }
        throw Wrong(builtin, "Float", value);
    }

    public static long Int(string builtin, JsonNode? value) =>
        Number(value) is { } number && IsInt(number) && number.TryGetInt64(out var n) ? n : throw Wrong(builtin, "Int", value);

    public static bool Bool(string builtin, JsonNode? value) =>
        value is JsonValue v && v.GetValueKind() is JsonValueKind.True or JsonValueKind.False
            ? v.GetValue<bool>()
            : throw Wrong(builtin, "Bool", value);

    public static string Str(string builtin, JsonNode? value) =>
        value is JsonValue v && v.GetValueKind() == JsonValueKind.String ? v.GetValue<string>() : throw Wrong(builtin, "Str", value);

    public static Dna DNA(string builtin, JsonNode? value) => new(Letters(builtin, "$dna", "DNA", value));

    public static Rna RNA(string builtin, JsonNode? value) => new(Letters(builtin, "$rna", "RNA", value));

    public static Protein Protein(string builtin, JsonNode? value) => new(Letters(builtin, "$protein", "Protein", value));

    public static JsonArray List(string builtin, JsonNode? value) =>
        value as JsonArray ?? throw Wrong(builtin, "List", value);

    public static Table Table(string builtin, JsonNode? value) =>
        Tagged(value, "$table") is JsonObject body ? BioLang.Table.FromWire(body) : throw Wrong(builtin, "Table", value);

    // A record is a plain object, or {"$record": {...}} when a key starts
    // with $; a map is {"$map": {...}}. The fields come back as one object.
    public static JsonObject Record(string builtin, JsonNode? value)
    {
        if (value is JsonObject fields && !fields.Any(f => f.Key.StartsWith('$'))) return fields;
        foreach (var tag in new[] { "$record", "$map" })
        {
            if (Tagged(value, tag) is JsonObject inner)
            {
                ((JsonObject)value!).Remove(tag);
                return inner;
            }
        }
        throw Wrong(builtin, "Record", value);
    }

    private static string Letters(string builtin, string tag, string type, JsonNode? value) =>
        Tagged(value, tag) is JsonValue v && v.TryGetValue<string>(out var letters) ? letters : throw Wrong(builtin, type, value);

    // The body of {"<tag>": body}, or null.
    private static JsonNode? Tagged(JsonNode? value, string tag) =>
        value is JsonObject o && o.Count == 1 && o.ContainsKey(tag) ? o[tag] : null;

    private static JsonElement? Number(JsonNode? value) =>
        value is JsonValue v && v.TryGetValue<JsonElement>(out var e) && e.ValueKind == JsonValueKind.Number ? e : null;

    // The wire format writes a Float with a fraction or an exponent.
    private static bool IsInt(JsonElement number) => number.GetRawText().IndexOfAny(['.', 'e', 'E']) < 0;

    private static BioLangException Wrong(string builtin, string expected, JsonNode? value) =>
        new("ReturnTypeError", $"{builtin} returned {TypeName(value)}, not {expected}", "");

    // The BioLang type of a wire value, for the message.
    internal static string TypeName(JsonNode? value) => value switch
    {
        null => "Nil",
        JsonArray => "List",
        JsonObject o when o.Count == 1 && o.First().Key.StartsWith('$') => o.First().Key switch
        {
            "$dna" => "DNA",
            "$rna" => "RNA",
            "$protein" => "Protein",
            "$set" => "Set",
            "$tuple" => "Tuple",
            "$table" => "Table",
            "$matrix" => "Matrix",
            "$map" => "Map",
            "$record" => "Record",
            "$float" => "Float",
            "$opaque" => o["$opaque"]?["type"]?.GetValue<string>() ?? "Opaque",
            var tag => tag,
        },
        JsonObject => "Record",
        JsonValue v => v.GetValueKind() switch
        {
            JsonValueKind.String => "Str",
            JsonValueKind.True or JsonValueKind.False => "Bool",
            JsonValueKind.Number => Number(v) is { } n && !IsInt(n) ? "Float" : "Int",
            _ => "Nil",
        },
        _ => value.GetType().Name,
    };
}
