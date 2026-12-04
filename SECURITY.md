# Security

## Reporting a vulnerability

Report privately, not in a public issue.

Use **Security → Report a vulnerability** on `oriclabs/biolang`. If that option
is not present, open a public issue asking a maintainer to open a private
channel — say only that you have a security report, with no details, no
reproducer, and no affected version.

A useful report says what an attacker controls, what they get, and how you
proved it. A `.bl` file that reproduces it is worth more than a description.

## The trust model

BioLang is a programming language, so the interesting question is not "can a
script do something dangerous" — of course it can, that is what a language is
for — but **which code is allowed to do it**.

### `bl run script.bl` — a local path is fully trusted

A local script gets every capability, exactly as `python script.py` does. It can
read your environment, write anywhere you can write, start a subprocess, and
send anything anywhere. That is the intended behaviour and always has been.

Reports of the form "a BioLang script can delete files" or "`py()` runs
arbitrary Python" describe the language working correctly and are not
vulnerabilities.

### `bl run <url>` — a remote script is not trusted

Fetched code runs under a capability policy enforced at `call_builtin`
(`crates/bl-runtime/src/policy.rs`). It starts restricted: file access confined
to the working directory, network fetches allowed, and subprocesses, environment
variables, and outbound POSTs denied until granted by name with `--allow`.

What the restricted policy does not do, so that nobody relies on it for more:

- It does not stop data leaving. A fetch is allowed, and a fetch carries
  whatever the script puts in the address or the headers. A remote script can
  read a file in the working directory and send its contents out. Run
  untrusted code in a folder that holds nothing private.
- It does not filter addresses. A remote script can reach `localhost`, private
  network ranges and cloud metadata addresses. `--allow-host` narrows the hosts
  a script may reach, and a redirect is followed only to a host on that list.
- `--allow env` on its own is enough to leak a secret, for the first reason
  above. Grant it only to a script you have read.
- `chat()` and `chat_code()` send the prompt to an LLM provider with your key,
  so they need `--allow net-write`.

These are known limits and are being narrowed; reports that go beyond them are
welcome.

This is where the interesting bugs are. In scope:

- Reaching a denied capability without the matching `--allow` — a builtin that
  is not classified, a call path that bypasses `call_builtin`, or an argument
  shape the check does not inspect.
- Escaping the working-directory confinement a remote run is given, or reaching
  a host outside `--allow-host`.
- Making `bl fetch` write outside the content-addressed cache — a filename
  taken from a URL path, a redirect, or a header.
- Defeating the SHA-256 pin, or getting `--sha256` to accept content it should
  not.
- Getting the confirmation prompt skipped for content that was never approved.

### `bl data fetch`, `bl lesson prepare` — verified, not trusted

The registry verifies a SHA-256 chain: the index names a manifest hash, the
manifest names a hash per file, every hop is checked. That proves the bytes are
unchanged since publication. It proves nothing about what they do.

A registry lesson that calls `py()` is exactly as dangerous as a gist that calls
`py()`. Registry content is not sandboxed, and "a published lesson could contain
malicious code" is a property of the design, not a vulnerability in it. Report
*malicious registry content* to the registry instead — see
`oriclabs/biolang-registry`, `SECURITY.md`.

Defeating the checksum chain — content that verifies but is not what the
publisher published — **is** a vulnerability.

## Known limitations

Stated because a limitation you know about is a design decision and one you do
not is a hole. None of these are secrets, and reports that restate them without
a concrete bypass will be closed with a pointer here.

**The capability policy is not an isolation boundary.** It is a gate inside the
process, and the process runs as the invoking user. Anything reaching the
operating system by a path that does not pass through `call_builtin` does not
pass the gate. The policy stops accidents and casual malice; it is not a defence
against code written specifically to defeat it. `--sandbox wasm` is intended to
be the real boundary and **is not implemented yet** — the flag refuses rather
than silently downgrading.

**Path confinement is lexical.** `escapes()` normalises `..` without touching
the disk, because the file usually does not exist yet when a write is checked.
A symlink already inside the confined root can therefore still point out of it.
A concrete symlink escape is worth reporting; the general observation is
documented here.

**The capability report understates.** `bl fetch` names what the source
*mentions*, by lexing it and looking at call positions. A call reached through a
variable does not appear. The report is advisory and never decides anything;
enforcement is the policy, which sees real calls as they happen. A report that
misses a call is expected. A *policy* that misses a call is a vulnerability.

**The registry index is unsigned.** It is fetched over HTTPS from
`raw.githubusercontent.com` and trusted on first use. Every hash below it is
checked against the index; the index is checked by TLS alone, so whoever can
write it can change code and hashes together. Signing and a transparency log are
planned. Until then, the trust baseline is immutable HTTPS URLs, SHA-256, and
repository review.

**Revocation depends on a fresh fetch.** A withdrawn registry entry is only
withdrawn for a client that re-reads the index.

**`--trust` means what it says.** It lifts every restriction. A remote script
run with `--trust` is a local script.

## Supported versions

Fixes land on `main` and ship in the next release. There are no long-term
support branches; if you are running an older release, the answer to a security
report will be to upgrade.

## Credentials

BioLang reads API keys from the environment (`NCBI_API_KEY`, `COSMIC_API_KEY`,
and others). Two consequences worth knowing:

- `env()` is a builtin. Any fully trusted script can read every variable in your
  environment. This is why `env` is denied by default for remote code. Granting
  `--allow env` does not also grant `--allow net-write`, but a script that can
  fetch can still send a value out in the address, so treat `--allow env` as
  trusting the script with your keys.
- `--param` values are recorded verbatim in `biolang.run/v1` run records. Do not
  pass secrets with `--param`; use the environment.

If you believe a credential has been exposed through BioLang, rotate it first
and report second.
