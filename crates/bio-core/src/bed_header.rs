//! Telling a BED header line from a record.

/// Whether `line` is a `track` or `browser` line of a BED file.
///
/// UCSC writes these as the keyword followed by a space and settings
/// (`track name=peaks`, `browser position chr1:1-100`). Matching on the prefix
/// alone also swallowed every record on a sequence whose name merely starts
/// with the keyword, such as a scaffold called `track1`.
pub fn is_bed_header_line(line: &str) -> bool {
    for keyword in ["track", "browser"] {
        let Some(rest) = line.strip_prefix(keyword) else {
            continue;
        };
        if rest.is_empty() || rest.starts_with(' ') {
            return true;
        }
        if rest.starts_with('\t') {
            // A tab after the keyword is a header unless what follows is a
            // start and an end: then it is a record on a sequence named so.
            let mut fields = rest[1..].split('\t');
            let is_number =
                |field: Option<&str>| field.is_some_and(|f| f.trim().parse::<u64>().is_ok());
            return !(is_number(fields.next()) && is_number(fields.next()));
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::is_bed_header_line;

    #[test]
    fn headers_and_records_are_told_apart() {
        for header in [
            "track",
            "track name=peaks description=\"x\"",
            "browser position chr1:1-100",
            "track\tname=a",
        ] {
            assert!(is_bed_header_line(header), "{header}");
        }
        for record in [
            "track1\t0\t10",
            "browserX\t5\t9\tb",
            "tracking\t1\t2",
            "track\t0\t10",
            "chr1\t0\t10",
        ] {
            assert!(!is_bed_header_line(record), "{record}");
        }
    }
}
