using System.Runtime.InteropServices;
using System.Text.Json;
using System.Text.Json.Nodes;

namespace BioLang;

/// <summary>What a call gave back: whether it worked, its value in the wire
/// format, what it printed, and the error if it failed.</summary>
public sealed record Result(bool Ok, JsonNode? Value, string Output, string? ErrorKind, string? ErrorMessage)
{
    internal static Result Parse(string json)
    {
        var node = JsonNode.Parse(json)!.AsObject();
        var error = node["error"] as JsonObject;
        return new Result(
            node["ok"]!.GetValue<bool>(),
            node["value"]?.DeepClone(),
            node["output"]?.GetValue<string>() ?? "",
            error?["kind"]?.GetValue<string>(),
            error?["message"]?.GetValue<string>());
    }

    /// <summary>The value, or a <see cref="BioLangException"/> if the call failed.</summary>
    public JsonNode? ValueOrThrow() =>
        Ok ? Value : throw new BioLangException(ErrorKind ?? "Error", ErrorMessage ?? "", Output);
}

/// <summary>A BioLang error, with what was printed before it.</summary>
public sealed class BioLangException(string kind, string message, string output)
    : Exception(message.StartsWith(kind + ":", StringComparison.Ordinal) ? message : $"{kind}: {message}")
{
    // A message from Eval already starts with its kind and points into the
    // source, so the kind is not added twice.
    /// <summary>The error's kind: NameError, TypeError, Interrupted...</summary>
    public string Kind { get; } = kind;
    /// <summary>What the call printed before the error.</summary>
    public string Output { get; } = output;
}

/// <summary>
/// A BioLang session: variables and functions persist across calls. Calls to
/// one session from several threads take turns. Dispose it to free the engine
/// state it holds.
/// </summary>
/// <remarks>
/// Every builtin is also a method (Builtins.g.cs): <c>session.GcContent(Wire.Dna("ATGC"))</c>
/// is <c>session.Call("gc_content", Wire.Dna("ATGC")).ValueOrThrow()</c>.
/// </remarks>
public sealed partial class Session : IDisposable
{
    private ulong _id;
    // Kept here so the garbage collector cannot free the delegate while the
    // library still holds a pointer to it.
    private Native.OutputCallback? _callback;
    // Held for each call, so calls take turns here rather than in the
    // engine's queue, and EvalAsync knows which call its interrupts reach.
    private readonly object _calls = new();

    private Result Run(Func<ulong, IntPtr> call)
    {
        lock (_calls)
        {
            return Result.Parse(Native.Take(call(Id)));
        }
    }

    /// <summary>Opens a session; throws if the library speaks another interface version.</summary>
    public Session()
    {
        // A library built for another interface would misread every call, so
        // refuse it here, as the Go and Dart packages do when they open it.
        var spoken = Native.InterfaceVersion();
        if (spoken != InterfaceVersion)
        {
            throw new InvalidOperationException(
                $"the BioLang library speaks interface {spoken}; this package speaks {InterfaceVersion}");
        }
        _id = Native.SessionOpen();
        if (_id == 0)
        {
            throw new InvalidOperationException("the BioLang engine could not open a session");
        }
    }

    /// <summary>The engine's version.</summary>
    public static string EngineVersion => Marshal.PtrToStringUTF8(Native.Version()) ?? "";

    /// <summary>The C interface version this SDK speaks.</summary>
    public const uint InterfaceVersion = 1;

    /// <summary>True when the loaded library speaks this SDK's interface version.</summary>
    public static bool LibraryMatches => Native.InterfaceVersion() == InterfaceVersion;

    /// <summary>Runs BioLang source; the value is the last expression's.</summary>
    public Result Eval(string source) => Run(id => Native.Eval(id, source));

    /// <summary>Calls a builtin, or a function the session defined, with wire values.</summary>
    public Result Call(string function, params JsonNode?[] arguments)
    {
        // Written out rather than put in a JsonArray, which would make each
        // node its child: a node passed to a second call would then throw
        // "the node already has a parent".
        var json = "[" + string.Join(",", arguments.Select(a => a?.ToJsonString() ?? "null")) + "]";
        return Run(id => Native.Call(id, function, json));
    }

    // The generated methods (Builtins.g.cs) call through these two. Optional
    // arguments not given are trailing nulls, left off the call.
    private JsonNode? InvokeBuiltin(string function, int required, JsonNode?[] arguments)
    {
        var count = arguments.Length;
        while (count > required && arguments[count - 1] is null) count--;
        return Returned(Call(function, arguments[..count]));
    }

    // `params` gives null for a lone null argument; that is one nil.
    private JsonNode? InvokeVariadic(string function, JsonNode?[] fixedArguments, JsonNode?[]? rest) =>
        Returned(Call(function, [.. fixedArguments, .. rest ?? [null]]));

    // A method returns only the value, so what the call printed goes to the
    // console, as it does from the Go and Dart packages; with OnOutput set,
    // the handler has had it already and there is nothing here.
    private static JsonNode? Returned(Result result)
    {
        if (result.Output.Length > 0) Console.Out.Write(result.Output);
        return result.ValueOrThrow();
    }

    /// <summary>A session variable.</summary>
    public Result Get(string name) => Run(id => Native.Get(id, name));

    /// <summary>Defines a session variable from a wire value.</summary>
    public Result Set(string name, JsonNode? value) =>
        Run(id => Native.Set(id, name, value?.ToJsonString() ?? "null"));

    /// <summary>
    /// Sends what the session prints to <paramref name="onOutput"/> as it is
    /// printed. It runs on the session's engine thread while a call waits;
    /// null puts printing back in each result's Output. The handler must not
    /// call back into this session.
    /// </summary>
    public void OnOutput(Action<string>? onOutput)
    {
        if (onOutput is null)
        {
            Native.SessionSetOutput(Id, IntPtr.Zero, IntPtr.Zero);
            _callback = null;
            return;
        }
        var callback = new Native.OutputCallback((_, text) => onOutput(Marshal.PtrToStringUTF8(text) ?? ""));
        Native.SessionSetOutput(Id, Marshal.GetFunctionPointerForDelegate(callback), IntPtr.Zero);
        _callback = callback;
    }

    /// <summary>
    /// Asks the running call to stop, from any thread: it returns a failed
    /// result of kind "Interrupted", and the session stays usable. Does
    /// nothing when no call is running.
    /// </summary>
    public void Interrupt() => Native.SessionInterrupt(Id);

    /// <summary>
    /// Runs <see cref="Eval"/> on a worker thread; cancelling the token
    /// interrupts it, and the result is a failure of kind "Interrupted". A
    /// token cancelled before the call starts stops it from starting.
    /// </summary>
    public async Task<Result> EvalAsync(string source, CancellationToken cancellation = default)
    {
        var id = Id;
        var state = new CallState();
        var call = Task.Run(() =>
        {
            lock (_calls)
            {
                lock (state) state.Started = true;
                try
                {
                    return cancellation.IsCancellationRequested
                        ? new Result(false, null, "", "Interrupted", "the call was cancelled before it started")
                        : Eval(source);
                }
                finally
                {
                    lock (state) state.Finished = true;
                }
            }
        });
        using var registration = cancellation.Register(() => _ = InterruptUntilFinished(id, state));
        return await call.ConfigureAwait(false);
    }

    private sealed class CallState
    {
        public bool Started;
        public bool Finished;
    }

    // An interrupt stops only a call that is running, and the token can be
    // cancelled before this call reaches the engine, so it is sent until the
    // call returns. It is sent only between Started and Finished, with the
    // state locked: then this call holds _calls, so the engine is running it
    // or no call at all. Before it starts (waiting behind another call),
    // nothing is sent; on its turn it sees the token and does not run.
    private static async Task InterruptUntilFinished(ulong id, CallState state)
    {
        while (true)
        {
            lock (state)
            {
                if (state.Finished) return;
                if (state.Started) Native.SessionInterrupt(id);
            }
            await Task.Delay(10).ConfigureAwait(false);
        }
    }

    private ulong Id => _id != 0 ? _id : throw new ObjectDisposedException(nameof(Session));

    /// <summary>Closes the session and frees its engine state. Disposing again does nothing.</summary>
    public void Dispose()
    {
        // Once closing returns, the library no longer calls the callback, even
        // from a call still running, so the delegate may go.
        var id = Interlocked.Exchange(ref _id, 0);
        if (id != 0)
        {
            Native.SessionClose(id);
            _callback = null;
        }
        GC.SuppressFinalize(this);
    }

    /// <summary>Closes a session that was not disposed.</summary>
    ~Session()
    {
        if (_id != 0)
        {
            Native.SessionClose(_id);
        }
    }
}

/// <summary>Wire values for the BioLang types JSON has no word for.</summary>
public static class Wire
{
    /// <summary>A DNA sequence; BioLang checks its letters.</summary>
    public static JsonNode Dna(string bases) => new JsonObject { ["$dna"] = bases };
    /// <summary>An RNA sequence; BioLang checks its letters.</summary>
    public static JsonNode Rna(string bases) => new JsonObject { ["$rna"] = bases };
    /// <summary>A protein sequence; BioLang checks its letters.</summary>
    public static JsonNode Protein(string residues) => new JsonObject { ["$protein"] = residues };
    /// <summary>A set: distinct values, in order.</summary>
    public static JsonNode Set(params JsonNode?[] items) => new JsonObject { ["$set"] = new JsonArray(items) };

    /// <summary>A table from column names and rows of values.</summary>
    public static JsonNode Table(string[] columns, params JsonNode?[][] rows) => new JsonObject
    {
        ["$table"] = new JsonObject
        {
            ["columns"] = new JsonArray(columns.Select(c => (JsonNode?)c).ToArray()),
            ["rows"] = new JsonArray(rows.Select(r => (JsonNode?)new JsonArray(r)).ToArray()),
        },
    };

    /// <summary>Plain .NET data (numbers, strings, lists, dictionaries) as a wire value.</summary>
    public static JsonNode? From<T>(T value) => JsonSerializer.SerializeToNode(value);
}
