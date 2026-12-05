# bigWig fixtures

`track.bw` and `track_uncompressed.bw` hold the 6,500 intervals of
`track.bedGraph` over three sequences (`track.chrom.sizes`), with and without
block compression. They were written by [bigtools](https://github.com/jackh726/bigtools)
0.5.8, the reference Rust implementation, which also read them back and got
the bedGraph's intervals.

BioLang's own reader (`crates/bl-bio/src/bigwig.rs`) is tested against them
in `crates/bl-bio/tests/bigwig_tests.rs`: an independent writer, and the
bedGraph as the answer.

`generate.rs` is the program that made them. It is not part of the build,
because bigtools needs a C library and an async runtime that reading a bigWig
does not, and its C library does not compile with every toolchain. To
regenerate, put it in a scratch crate that depends on `bigtools` (features
`read` and `write`, no defaults) and `tokio`, and run it with this directory
as its argument. With MSVC, set `CFLAGS=/std:c11`.
