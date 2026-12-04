# Running code from a URL

What `bl fetch` and `bl run <url>` do, what a fetched script may and may not do, and where the limits of that protection are.


A `.bl` file is source, not data. The runtime gives every script `env()` for any
environment variable, `http_post()` for any destination, `py()` and `r()` for a
full Python or R interpreter, and `container_run()` for a shell. Running a
script somebody linked you is therefore `curl | bash` with a friendlier
extension, and `bl` treats it that way.

`bl fetch` downloads and describes, without running anything:

```bash
bl fetch https://example.org/qc.bl
```

```
Fetched:
  from    https://example.org/qc.bl
  sha256  095af0c1bd2c94bbad2254268b0aa895fd11184f372e3c8856733f5996cf1d8c
  size    214 bytes
  calls   env, http_post
  needs   env, net-write
  file    ~/.biolang/remote/095af0c1.../qc.bl
```

`bl run <url>` fetches, shows the same report, asks once, and then runs under a
policy that starts restricted:

| | |
|---|---|
| **allowed** | reading and writing files under the working directory, fetching over the network |
| **denied** | subprocesses (`py`, `r`, `container_run`, `tool`, `rsync`, the SRA tools), environment variables, outbound POSTs and uploads, file access outside the working directory |

A denial names the flag that lifts it, so widening is deliberate:

```bash
# grant only what the script legitimately needs
bl run https://example.org/qc.bl --allow env --allow-host rest.uniprot.org

# lift every restriction, once you have read it
bl run https://example.org/qc.bl --trust
```

Granting one thing does not grant the next: `--allow env` lets the script read
an API key and still refuses to POST it anywhere.

The confirmation is keyed on the SHA-256 rather than the URL. Re-running
identical bytes never asks twice, and a script that changes behind its URL asks
again — which is the behaviour a mutable URL requires and a version number
cannot provide. `--sha256` pins the content you reviewed and doubles as the
confirmation, so a pinned remote run works unattended:

```bash
bl run https://example.org/qc.bl --sha256 095af0c1bd2c...
```

Downloads are HTTPS-only, capped at 8 MB, and do not follow redirects — a
redirect chain would move the choice of which host serves the code from the
person who typed the URL to whoever controls the first hop. The filename comes
from the URL only when it is already safe; anything else is stored as
`remote.bl` rather than rewritten.

## What this is and is not

The policy is a gate at `call_builtin`, inside the process. It stops accidents
and casual malice, and it makes a script state its requirements up front. It is
**not** an isolation boundary: the process still runs as you, and a path to the
OS that does not go through a builtin does not pass the gate.

`--sandbox wasm` is the real boundary, and is being built. In a WASM guest the
dangerous modules are not blocked but absent — `container`, `http`, `interop`,
`fs` and `apis` sit behind `#[cfg(feature = "native")]`, so a build without that
feature cannot reach them however hard it tries. A deny-list is a list somebody
forgets to extend when they add the twenty-third API client; a missing module
cannot be forgotten.

It is behind a cargo feature because wasmtime adds roughly 15 MB to a 42 MB
binary, which is a poor trade for everyone who never runs remote code:

```bash
cargo install biolang --features sandbox
```

Until the host lands, `--sandbox wasm` refuses rather than silently running
under the weaker policy. Believing in a boundary that is not there is worse than
knowing you lack one.

## The registry is verified, not trusted

`bl data fetch` and `bl lesson prepare` verify a SHA-256 chain: the index names
a manifest hash, the manifest names a hash per file, and every hop is checked.
That proves the bytes are unchanged since publication. It proves nothing about
what they do — a registry lesson that calls `py()` is exactly as dangerous as a
gist that calls `py()`, and the registry index itself is unsigned and trusted on
first use.

So the policy is decided by what code asks for, not by where it came from.
Provenance changes the prompt, never the permissions.

[SECURITY.md](../SECURITY.md) states the trust model in full: what counts as a
vulnerability, what is working as designed, and the limitations that are known
rather than hidden.

---

[Back to the README](../README.md)
