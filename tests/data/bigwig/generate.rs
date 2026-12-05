//! Writes the bigWig fixtures for BioLang's reader tests with bigtools, the
//! reference implementation, and checks bigtools reads them back.
use std::collections::HashMap;
use std::path::Path;

use bigtools::beddata::BedParserStreamingIterator;
use bigtools::{BigWigRead, BigWigWrite};

fn main() {
    let out = std::env::args().nth(1).expect("output directory");
    let out = Path::new(&out);
    let mut intervals: Vec<(String, u32, u32, f32)> = Vec::new();
    let mut sizes = HashMap::new();
    let mut seed = 12345u64;
    let mut next = |below: u64| {
        seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        (seed >> 33) % below
    };
    for (chrom, count) in [("chr1", 5000), ("chr2", 1200), ("chrM", 300)] {
        let mut at = 0u32;
        for _ in 0..count {
            at += next(40) as u32;
            let end = at + 1 + next(60) as u32;
            intervals.push((chrom.to_string(), at, end, next(5000) as f32 / 8.0));
            at = end;
        }
        sizes.insert(chrom.to_string(), at + 1000);
    }
    let bedgraph = out.join("track.bedGraph");
    let text: String = intervals.iter().map(|(c, s, e, v)| format!("{c}\t{s}\t{e}\t{v}\n")).collect();
    std::fs::write(&bedgraph, text).unwrap();
    let mut sizes_text: Vec<String> = sizes.iter().map(|(c, n)| format!("{c}\t{n}\n")).collect();
    sizes_text.sort();
    std::fs::write(out.join("track.chrom.sizes"), sizes_text.concat()).unwrap();

    for (name, compress) in [("track.bw", true), ("track_uncompressed.bw", false)] {
        let runtime = tokio::runtime::Builder::new_multi_thread().worker_threads(2).build().unwrap();
        let mut writer = BigWigWrite::create_file(out.join(name), sizes.clone()).unwrap();
        writer.options.compress = compress;
        // Small blocks, so a small file still has an index several levels deep.
        writer.options.items_per_slot = 64;
        writer.options.block_size = 16;
        let data = BedParserStreamingIterator::from_bedgraph_file(std::fs::File::open(&bedgraph).unwrap(), false);
        writer.write(data, runtime).unwrap();

        let mut reader = BigWigRead::open_file(out.join(name)).unwrap();
        let mut back = Vec::new();
        for chrom in ["chr1", "chr2", "chrM"] {
            for v in reader.get_interval(chrom, 0, sizes[chrom]).unwrap() {
                let v = v.unwrap();
                back.push((chrom.to_string(), v.start, v.end, v.value));
            }
        }
        assert_eq!(back, intervals, "{name}");
        println!("{name}: {} intervals, {} bytes", back.len(), std::fs::metadata(out.join(name)).unwrap().len());
    }
}
