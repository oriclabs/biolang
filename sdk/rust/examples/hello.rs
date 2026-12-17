//! The first program of the README: `cargo run -p biolang --example hello`.

use biolang::{args, Dna, Session, Table, Value};

fn main() -> biolang::Result<()> {
    let bl = Session::new()?;

    let seq = Dna::new("ATGCGA");
    println!("{}", bl.gc_content(&seq)?); // 0.5
    println!("{}", bl.translate(&seq)?); // MR

    // Which genes changed? Two controls, two treated.
    let cpm = Table::new(
        ["gene", "ctrl_1", "ctrl_2", "drug_1", "drug_2"],
        vec![
            args!["TP53", 120, 131, 262, 251],
            args!["MYC", 45, 48, 46, 43],
            args!["EGFR", 300, 291, 305, 298],
        ],
    )?;
    let result = bl.diff_expr(cpm, vec![0, 0, 1, 1])?;
    println!("{:?}", result.columns);
    println!("{}", Value::List(result.rows[0].clone()));
    Ok(())
}
