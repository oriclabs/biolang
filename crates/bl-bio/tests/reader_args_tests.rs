//! A reader's second argument is a mode or a region. Anything else used to be
//! ignored, which turned a typo in a region into a read of the whole file.

use bl_bio::call_bio_builtin;
use bl_core::value::{RecordMap, Value};

fn record(key: &str, value: Value) -> Value {
    let mut map = RecordMap::new();
    map.insert(key.to_string(), value);
    Value::Record(map.into())
}

fn refusal(name: &str, second: Value) -> String {
    match call_bio_builtin(name, vec![Value::Str("no-such-file.dat".into()), second]) {
        Ok(_) => panic!("{name}() accepted its second argument"),
        Err(e) => e.to_string(),
    }
}

#[test]
fn a_second_argument_that_is_neither_mode_nor_region_is_an_error() {
    for reader in ["read_bam", "read_vcf", "read_bed", "read_gff", "read_fasta"] {
        let typo = refusal(reader, record("reg", Value::Str("chr1:1-100".into())));
        assert!(
            typo.contains("reg") && typo.contains("region"),
            "{reader}: {typo}"
        );
        let number = refusal(reader, record("region", Value::Int(123)));
        assert!(number.contains("region must be"), "{reader}: {number}");
        let wrong_type = refusal(reader, Value::Int(42));
        assert!(
            wrong_type.contains("second argument"),
            "{reader}: {wrong_type}"
        );
    }
}

#[test]
fn a_valid_second_argument_gets_as_far_as_the_file() {
    for second in [
        Value::Str("table".into()),
        Value::Str("chr1:1-100".into()),
        record("region", Value::Str("chr1".into())),
        record("stream", Value::Bool(false)),
    ] {
        let message = refusal("read_bed", second);
        assert!(
            message.to_lowercase().contains("not found") || message.contains("cannot open"),
            "{message}"
        );
    }
}

#[test]
fn the_streaming_readers_take_a_region_and_get_as_far_as_the_file() {
    for short in ["bam", "vcf", "bed", "gff", "fasta"] {
        for second in [
            Value::Str("chr1:1-100".into()),
            record("region", Value::Str("chr1:1-100".into())),
        ] {
            let message = refusal(short, second);
            assert!(
                message.to_lowercase().contains("not found"),
                "{short}: {message}"
            );
        }
        let not_text = refusal(short, record("region", Value::Int(5)));
        assert!(not_text.contains("region must be"), "{short}: {not_text}");
        let wrong_type = refusal(short, Value::Int(7));
        assert!(
            wrong_type.contains("second argument"),
            "{short}: {wrong_type}"
        );
    }
}

#[test]
fn the_streaming_readers_refuse_an_option_they_do_not_have() {
    for short in ["bam", "vcf", "bed", "gff", "fasta"] {
        let typo = refusal(short, record("reg", Value::Str("chr1:1-100".into())));
        assert!(typo.contains("no option 'reg'"), "{short}: {typo}");
        let unknown = refusal(short, record("foo", Value::Bool(true)));
        assert!(unknown.contains("no option 'foo'"), "{short}: {unknown}");
        let not_a_flag = refusal(short, record("stream", Value::Str("no".into())));
        assert!(
            not_a_flag.contains("stream must be true or false"),
            "{short}: {not_a_flag}"
        );
        // The two modes still get as far as the file.
        for mode in [
            record("stream", Value::Bool(false)),
            record("table", Value::Bool(true)),
        ] {
            let message = refusal(short, mode);
            assert!(!message.contains("option"), "{short}: {message}");
        }
    }
    let not_a_flag = refusal("read_bed", record("stream", Value::Int(0)));
    assert!(
        not_a_flag.contains("stream must be true or false"),
        "{not_a_flag}"
    );
}
