//! Isolation modes for running code this machine has no reason to trust.
//!
//! Two of them, and they are not equivalent.
//!
//! `policy` is [`bl_runtime::policy`]: a gate at `call_builtin` that refuses
//! capabilities the run was not granted. It costs about 320 KB in the binary,
//! is always compiled in, and stops a downloaded script from reading your API
//! keys or shelling out. What it is not is a security boundary — the process
//! still runs as you, and anything reaching the OS by a path that does not pass
//! through `call_builtin` is not seen by it.
//!
//! `wasm` is the real one. The dangerous modules — `container`, `http`,
//! `interop`, `fs`, `apis` — sit behind `#[cfg(feature = "native")]` in
//! `bl-runtime`, so a build without that feature does not contain them. Not
//! blocked: absent. A deny-list is a list somebody forgets to extend when they
//! add the twenty-third API client; a missing module cannot be forgotten. The
//! host then hands back only what it chooses to, as explicit imports, and
//! wasmtime's fuel and memory limits cap what a runaway script can spend.
//!
//! The catch, and why this is behind a cargo feature rather than always on:
//! wasmtime is a compiler and a runtime, and linking it costs roughly 15 MB
//! against a 42 MB binary. Most people never run a remote script, and making
//! all of them carry a third of a binary for it is the wrong default. So the
//! feature is opt-in, and a build without it says so plainly and names the one
//! command that fixes it rather than failing with a flag error.

use std::fmt;

/// How much isolation a run gets.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    /// Capability gate inside this process. Always available.
    Policy,
    /// WASM guest with an explicit import surface. Requires the `sandbox` feature.
    Wasm,
}

impl Mode {
    pub fn parse(value: &str) -> Result<Self, String> {
        match value.trim().to_ascii_lowercase().as_str() {
            "policy" | "native" => Ok(Mode::Policy),
            "wasm" | "wasi" => Ok(Mode::Wasm),
            other => Err(format!(
                "unknown sandbox mode '{other}'; expected 'policy' or 'wasm'"
            )),
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Mode::Policy => "policy",
            Mode::Wasm => "wasm",
        }
    }

    /// Whether this build can actually provide the mode.
    pub fn available(self) -> bool {
        match self {
            Mode::Policy => true,
            Mode::Wasm => cfg!(feature = "sandbox"),
        }
    }
}

impl fmt::Display for Mode {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.as_str())
    }
}

/// What to tell someone who asked for a mode this build does not carry.
///
/// Phrased as an instruction rather than a refusal: the person asked for *more*
/// safety than the binary can give, which deserves the command that supplies it
/// and an honest sentence about what they have meanwhile — not an error that
/// reads as though they did something wrong.
pub fn unavailable_message(mode: Mode) -> String {
    match mode {
        Mode::Policy => String::new(),
        Mode::Wasm => concat!(
            "this build of bl does not include the WASM sandbox.\n",
            "\n",
            "  Install a build that does:\n",
            "      cargo install biolang --features sandbox\n",
            "\n",
            "  It is not the default because wasmtime adds roughly 15 MB to the\n",
            "  binary, which is a poor trade for everyone who never runs remote code.\n",
            "\n",
            "  Meanwhile `bl run <url>` still applies the capability policy: no\n",
            "  subprocesses, no environment variables, no outbound POSTs, and file\n",
            "  access confined to the working directory. That stops accidents and\n",
            "  casual malice. It is not isolation — the process runs as you — so for\n",
            "  code you genuinely distrust, install the sandbox build first."
        )
        .to_owned(),
    }
}

/// What to tell someone whose build carries the feature but not yet the host.
///
/// The cargo feature and this module landed before the wasmtime embedding did.
/// Saying so is the only defensible option: the alternative is a `--sandbox
/// wasm` that quietly runs under the weaker policy, and somebody trusting an
/// isolation boundary that is not there is strictly worse off than somebody who
/// was told to wait.
pub fn not_yet_implemented_message() -> String {
    concat!(
        "the WASM sandbox host is not implemented in this build yet.\n",
        "\n",
        "  The capability policy is complete and enforced; the wasmtime guest\n",
        "  that would make it a real isolation boundary is still being built.\n",
        "  Until it lands, `--sandbox wasm` refuses rather than silently running\n",
        "  under the weaker policy, because believing in a boundary that is not\n",
        "  there is worse than knowing you do not have one.\n",
        "\n",
        "  Run without --sandbox to use the capability policy, which denies\n",
        "  subprocesses, environment variables and outbound POSTs, and confines\n",
        "  file access to the working directory."
    )
    .to_owned()
}

/// Resolve the requested mode against what this build supports.
///
/// An explicit `--sandbox wasm` that cannot be honoured is an error, because
/// silently downgrading the isolation somebody asked for by name is the one
/// outcome that would actually be dangerous.
pub fn resolve(requested: Option<&str>) -> Result<Mode, String> {
    let Some(requested) = requested else {
        return Ok(Mode::Policy);
    };
    let mode = Mode::parse(requested)?;
    if !mode.available() {
        return Err(unavailable_message(mode));
    }
    if mode == Mode::Wasm {
        return Err(not_yet_implemented_message());
    }
    Ok(mode)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_default_mode_is_the_one_that_always_works() {
        assert_eq!(resolve(None).unwrap(), Mode::Policy);
        assert!(Mode::Policy.available());
    }

    #[test]
    fn mode_names_round_trip_and_accept_aliases() {
        assert_eq!(Mode::parse("policy").unwrap(), Mode::Policy);
        assert_eq!(Mode::parse("native").unwrap(), Mode::Policy);
        assert_eq!(Mode::parse("wasm").unwrap(), Mode::Wasm);
        assert_eq!(Mode::parse("WASI").unwrap(), Mode::Wasm);
        assert_eq!(Mode::Policy.as_str(), "policy");
    }

    #[test]
    fn an_unknown_mode_says_what_the_choices_are() {
        let error = Mode::parse("chroot").unwrap_err();
        assert!(error.contains("'policy' or 'wasm'"), "{error}");
    }

    /// The point of the feature flag is the advice, so the advice is tested.
    #[cfg(not(feature = "sandbox"))]
    #[test]
    fn asking_for_wasm_without_the_feature_names_the_install_command() {
        let error = resolve(Some("wasm")).unwrap_err();
        assert!(
            error.contains("cargo install biolang --features sandbox"),
            "{error}"
        );
        assert!(error.contains("15 MB"), "{error}");
        // And says what protection is in force meanwhile, so the reader is not
        // left thinking a plain remote run is unguarded.
        assert!(error.contains("capability policy"), "{error}");
    }

    #[cfg(not(feature = "sandbox"))]
    #[test]
    fn a_build_without_the_feature_does_not_claim_to_have_it() {
        assert!(!Mode::Wasm.available());
    }

    /// With the feature on, the flag is honest about the host being unbuilt
    /// rather than resolving to a mode nothing implements.
    #[cfg(feature = "sandbox")]
    #[test]
    fn a_build_with_the_feature_says_the_host_is_not_ready_yet() {
        let error = resolve(Some("wasm")).unwrap_err();
        assert!(
            error.contains("not implemented in this build yet"),
            "{error}"
        );
        assert!(
            error.contains("refuses rather than silently running"),
            "{error}"
        );
    }

    #[test]
    fn the_pending_notice_never_suggests_the_run_was_isolated() {
        let text = not_yet_implemented_message();
        assert!(text.contains("capability policy"), "{text}");
        assert!(
            !text.to_lowercase().contains("sandboxed successfully"),
            "{text}"
        );
    }
}
