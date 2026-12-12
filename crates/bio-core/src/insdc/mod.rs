//! GenBank and EMBL flat files: records, annotations, features and feature
//! locations.
//!
//! Written from the published formats:
//!
//! * the GenBank flat file format, section 3 of the GenBank release notes
//!   (<https://ftp.ncbi.nih.gov/genbank/gbrel.txt>);
//! * the EMBL flat file format, section 3 of the EMBL user manual
//!   (<https://ftp.ebi.ac.uk/pub/databases/embl/doc/usrman.txt>);
//! * the INSDC Feature Table Definition, which both share
//!   (<https://www.insdc.org/submitting-standards/feature-table/>).
//!
//! Positions are kept as the files write them: 1-based, with the end
//! included. A record that breaks the format is an error naming the line.

mod location;
mod read;
mod write;

pub use location::{
    extract, feature_positions, parse_location, parse_transl_except, Location, Operator, Part,
    Position,
};
pub use read::Reader;
pub use write::write_record;

use std::fmt;

/// Which of the two layouts a record came from, or is written in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Flavor {
    GenBank,
    Embl,
}

/// What is wrong with a file, and on which line (from 1).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParseError {
    pub line: usize,
    pub message: String,
}

impl fmt::Display for ParseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "line {}: {}", self.line, self.message)
    }
}

/// The values given for one qualifier of a feature; `None` for one written
/// without a value, such as `/pseudo`.
pub type QualifierValues = Vec<Option<String>>;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Feature {
    pub kind: String,
    /// The location as the file has it, without spaces.
    pub location_text: String,
    pub location: Location,
    pub qualifiers: Vec<(String, QualifierValues)>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Reference {
    pub number: Option<i64>,
    /// The stretches of the sequence it covers, 1-based with the end
    /// included; empty for `(sites)`.
    pub ranges: Vec<(i64, i64)>,
    pub authors: String,
    pub consortium: String,
    pub title: String,
    pub journal: String,
    pub medline: String,
    pub pubmed: String,
    pub remark: String,
}

/// One `##Name-START##` block of a comment: its name and its `key :: value`
/// lines.
pub type CommentBlock = (String, Vec<(String, String)>);

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Record {
    pub flavor: Flavor,
    pub name: String,
    pub accessions: Vec<String>,
    pub version: Option<i64>,
    pub description: String,
    /// The length the first line gives.
    pub length: Option<i64>,
    pub molecule_type: String,
    pub topology: String,
    pub division: String,
    pub date: String,
    pub keywords: Vec<String>,
    pub source: String,
    pub organism: String,
    pub taxonomy: Vec<String>,
    pub dbxrefs: Vec<String>,
    pub references: Vec<Reference>,
    pub comment: String,
    pub structured_comment: Vec<CommentBlock>,
    pub contig: String,
    /// Header lines with no field of their own (`SEGMENT`, `DBSOURCE`,
    /// `PRIMARY`...), by lowercase name.
    pub other: Vec<(String, String)>,
    pub features: Vec<Feature>,
    /// Upper-case sequence; `None` when the record has none (a `CONTIG` line
    /// instead, or nothing).
    pub sequence: Option<String>,
    pub protein: bool,
    /// The line the record starts on.
    pub line: usize,
}

impl Record {
    pub fn new(flavor: Flavor) -> Self {
        Record {
            flavor,
            name: String::new(),
            accessions: Vec::new(),
            version: None,
            description: String::new(),
            length: None,
            molecule_type: String::new(),
            topology: String::new(),
            division: String::new(),
            date: String::new(),
            keywords: Vec::new(),
            source: String::new(),
            organism: String::new(),
            taxonomy: Vec::new(),
            dbxrefs: Vec::new(),
            references: Vec::new(),
            comment: String::new(),
            structured_comment: Vec::new(),
            contig: String::new(),
            other: Vec::new(),
            features: Vec::new(),
            sequence: None,
            protein: false,
            line: 0,
        }
    }

    /// `accession.version`, or the accession, or the name.
    pub fn id(&self) -> String {
        match (self.accessions.first(), self.version) {
            (Some(accession), Some(version)) => format!("{accession}.{version}"),
            (Some(accession), None) => accession.clone(),
            (None, _) => self.name.clone(),
        }
    }

    pub fn circular(&self) -> bool {
        self.topology == "circular"
    }
}
