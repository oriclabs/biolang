# Using the `bl` command

The everyday commands, and how to record a run so it can be repeated and reviewed. The full reference is on the website: [CLI reference](https://biolang.dev/docs/tools/cli.html).

## Everyday commands

```bash
# Run a script
bl run analysis.bl

# Interactive REPL
bl repl

# Inspect a script from a URL without running it
bl fetch https://example.org/qc.bl

# Run it: fetched, reported, confirmed, then run under a restricted policy
bl run https://example.org/qc.bl

# Grant what it actually needs, and nothing else
bl run https://example.org/qc.bl --allow env --allow-host rest.uniprot.org

# Pin the exact bytes you reviewed; doubles as the confirmation, so this
# works unattended in CI
bl run https://example.org/qc.bl --sha256 095af0c1...

# Discover and explicitly download registered data
bl data search "single cell" --category teaching
bl data info oriclabs/nhanes-bdsr-teaching
bl data fetch oriclabs/nhanes-bdsr-teaching
bl data path oriclabs/nhanes-bdsr-teaching

# Prepare and run a CLI project exported by Studio
bl lesson prepare lesson-data.json
bl lesson run lesson-data.json

# Verify cached project inputs and run without network access
bl lesson run lesson-data.json --offline

# Plots: auto, image, kitty, iterm, sixel, blocks, unicode, ascii, file,
# open, raw, or none. `auto` draws in a terminal, as an image where it is known
# to show them, and leaves redirected output as SVG
bl --plot ascii
bl --plot file --plot-dir results

# Start language server (for editor integration)
bl lsp

# Let an AI assistant run BioLang, confined to one folder (see mcp.md)
bl mcp --root ~/projects/outbreak

# Run a literate notebook
bl notebook analysis.bln

# Export notebook to HTML
bl notebook analysis.bln --export html

# Check for updates
bl version

# Upgrade to the latest release
bl upgrade
```

## Reproducible recorded runs

For an analysis you may need to rerun, review, or describe in a methods
section, declare its inputs and outputs and save a machine-readable run record:

```bash
bl --no-gpu run analysis.bl \
  --record results/run.json \
  --input data/filtered_feature_bc_matrix \
  --output results/clusters.tsv \
  --param resolution=0.8 \
  --param label=treated \
  --seed 42
```

Parameters retain JSON types and are read inside the script without editing it:

```biolang
let resolution = run_param("resolution", 0.8)
let label = run_param("label", "sample")
```

Recorded parameters are stored verbatim. Do not pass passwords, tokens, or
other secrets with `--param`; use the environment or a credential provider.

The `biolang.run/v1` JSON records hashes for the script, imported BioLang
modules, executable, declared inputs, declared outputs, and nearest
`biolang.toml`, together with typed parameters, seed, CPU/GPU decision,
BioLang version, elapsed time, and peak resident memory. Missing declared
inputs stop the script before it can create outputs; a missing declared output
makes the completed run fail its postflight check.
Input discovery is deliberately explicit: a path is tracked only when passed
with `--input`. Keep the record beside, rather than inside, any declared input
or output directory; otherwise writing it would invalidate that directory's
hash and the CLI rejects the layout.

---

[Back to the README](../README.md)
