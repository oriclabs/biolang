# Galaxy fixture

`qc.ga` is the Quality Control workflow of the Galaxy Training Network
tutorial "Quality Control" (sequence analysis topic), from
[galaxyproject/training-material](https://github.com/galaxyproject/training-material).
Test input for `galaxy_to_bl` (crates/bl-runtime/src/nf_parse.rs).

It is trimmed: each step keeps the fields `galaxy_to_bl` reads (`id`, `type`,
`label`, `name`, `tool_id`, `tool_version`, `tool_state`, `input_connections`,
`inputs`, `outputs`, `annotation`); layout, UUIDs and post-job actions were
removed.

The training material is licensed under the MIT License, Copyright the
Galaxy Training Network contributors.
