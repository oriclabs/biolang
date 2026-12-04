# Working on BioLang

How the source is laid out. To build it, see [Installing BioLang](install.md#from-source); to contribute, see [CONTRIBUTING.md](../CONTRIBUTING.md).

## Crate Structure

```
crates/
  bio-core/    -- Shared bio types (DNA, RNA, Protein, Variant, Gene, etc.)
  bl-core/     -- AST, Value, Table, Type, Span, Error
  bl-lexer/    -- Tokenizer
  bl-parser/   -- Recursive descent + Pratt expression parser
  bl-runtime/  -- Tree-walking interpreter, 1000+ builtins
  bl-bio/      -- FASTA/FASTQ/BED/GFF/VCF I/O
  bl-apis/     -- Bio API clients (NCBI, Ensembl, UniProt, etc.)
  bl-compiler/ -- Bytecode compiler (experimental)
  bl-jit/      -- JIT via Cranelift (feature-gated)
  bl-repl/     -- Interactive REPL
  bl-lsp/      -- Language Server Protocol
  bl-cli/      -- CLI binary (bl)
  bl-convert/  -- Optional safe format-conversion CLI (bl-convert)
```

---

[Back to the README](../README.md)
