using System.Runtime.InteropServices;

namespace BioLang;

/// <summary>
/// The C interface in crates/bl-ffi/include/biolang.h. Only this file and
/// <see cref="Session"/> touch native memory; every string the library returns
/// is copied and freed in <see cref="Take"/>.
/// </summary>
internal static partial class Native
{
    private const string Library = "biolang";

    static Native()
    {
        // On iOS the engine is a static library linked into the app itself
        // (the package's buildTransitive/BioLang.targets links it), so the
        // library "biolang" is the app's own executable. Mac Catalyst reports
        // IsIOS too, but the package carries nothing for it.
        if (OperatingSystem.IsIOS() && !OperatingSystem.IsMacCatalyst())
        {
            NativeLibrary.SetDllImportResolver(typeof(Native).Assembly, (name, _, _) =>
                name == Library ? NativeLibrary.GetMainProgramHandle() : IntPtr.Zero);
        }
    }

    [LibraryImport(Library, EntryPoint = "bl_version")]
    internal static partial IntPtr Version();

    [LibraryImport(Library, EntryPoint = "bl_interface_version")]
    internal static partial uint InterfaceVersion();

    [LibraryImport(Library, EntryPoint = "bl_session_open")]
    internal static partial ulong SessionOpen();

    [LibraryImport(Library, EntryPoint = "bl_session_close")]
    internal static partial int SessionClose(ulong session);

    [LibraryImport(Library, EntryPoint = "bl_session_set_output")]
    internal static partial int SessionSetOutput(ulong session, IntPtr callback, IntPtr context);

    [LibraryImport(Library, EntryPoint = "bl_session_interrupt")]
    internal static partial int SessionInterrupt(ulong session);

    [LibraryImport(Library, EntryPoint = "bl_eval", StringMarshalling = StringMarshalling.Utf8)]
    internal static partial IntPtr Eval(ulong session, string source);

    [LibraryImport(Library, EntryPoint = "bl_call", StringMarshalling = StringMarshalling.Utf8)]
    internal static partial IntPtr Call(ulong session, string name, string arguments);

    [LibraryImport(Library, EntryPoint = "bl_get", StringMarshalling = StringMarshalling.Utf8)]
    internal static partial IntPtr Get(ulong session, string name);

    [LibraryImport(Library, EntryPoint = "bl_set", StringMarshalling = StringMarshalling.Utf8)]
    internal static partial IntPtr Set(ulong session, string name, string value);

    [LibraryImport(Library, EntryPoint = "bl_string_free")]
    internal static partial void StringFree(IntPtr text);

    /// <summary>Copies a string the library returned, then frees it.</summary>
    internal static string Take(IntPtr text)
    {
        if (text == IntPtr.Zero)
        {
            throw new InvalidOperationException("the BioLang library returned no result");
        }
        try
        {
            return Marshal.PtrToStringUTF8(text) ?? "";
        }
        finally
        {
            StringFree(text);
        }
    }
}
