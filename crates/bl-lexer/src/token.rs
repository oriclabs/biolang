use bl_core::span::Span;
use std::fmt;

#[derive(Debug, Clone, PartialEq)]
pub struct Token {
    pub kind: TokenKind,
    pub span: Span,
    /// A pipe that began a line. The newline before it is removed, so that
    /// the pipeline reads as one expression; this keeps the fact that it was
    /// there, which ends a trailing lambda (`|> map |x| x * 2`) before it.
    pub starts_line: bool,
}

impl Token {
    pub fn new(kind: TokenKind, span: Span) -> Self {
        Self {
            kind,
            span,
            starts_line: false,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum TokenKind {
    // Literals
    Int(i64),
    Float(f64),
    Str(String),

    // Bio literals
    DnaLit(String),
    RnaLit(String),
    ProteinLit(String),
    QualLit(String),

    // Identifier
    Ident(String),

    // Keywords
    Let,
    Fn,
    If,
    Else,
    For,
    In,
    While,
    Break,
    Continue,
    Match,
    Return,
    Assert,
    Try,
    Catch,
    Pipeline,
    Import,
    True,
    False,
    Nil,
    Yield,
    Enum,
    Struct,
    Async,
    Await,
    Trait,
    Impl,
    Const,
    With,
    Then,
    Unless,
    Guard,
    Do,
    End,
    When,
    Defer,
    As,
    Stage,
    Parallel,
    Not,
    From,
    Given,
    Otherwise,
    Retry,
    Where,
    Into,

    // Regex literal: /pattern/flags
    RegexLit(String, String),

    // F-string literal: f"hello {name}"
    FStr(String),

    // Doc comment: ## ...
    DocComment(String),

    // Regular source comment: # ...
    Comment { text: String, inline: bool },

    // Operators
    Plus,             // +
    Minus,            // -
    Star,             // *
    StarStar,         // **
    Slash,            // /
    Percent,          // %
    DotDot,           // ..
    DotDotEq,         // ..=
    DotDotDot,        // ...
    PlusPlus,         // ++
    PlusEq,           // +=
    MinusEq,          // -=
    StarEq,           // *=
    SlashEq,          // /=
    QuestionQuestion, // ??
    QuestionDot,      // ?.
    QuestionEq,       // ?=
    HashLBrace,       // #{
    At,               // @
    EqEq,             // ==
    Neq,              // !=
    Lt,               // <
    Gt,               // >
    Le,               // <=
    Ge,               // >=
    Amp,              // & (bitwise AND)
    And,              // &&
    Or,               // ||
    Bang,             // !
    Caret,            // ^ (bitwise XOR)
    Shl,              // <<
    Shr,              // >>
    Eq,               // =
    PipeOp,           // |>
    TapPipe,          // |>>
    Tilde,            // ~
    Dot,              // .
    Colon,            // :
    Comma,            // ,
    Arrow,            // ->
    FatArrow,         // =>

    // Delimiters
    LParen,   // (
    RParen,   // )
    LBrace,   // {
    RBrace,   // }
    LBracket, // [
    RBracket, // ]
    Bar,      // | (for lambda params)

    // Special
    Newline,
    Eof,
}

/// Declares the reserved words once, as both the lexer's lookup and a list
/// that can be read. They were a `match` here and a second list wherever
/// something else had to know what a keyword is; the second list fell behind.
macro_rules! keywords {
    ($($word:literal => $kind:ident,)*) => {
        /// Every reserved word, in the order declared.
        pub const KEYWORDS: &'static [&'static str] = &[$($word),*];

        pub fn keyword_from_str(s: &str) -> Option<TokenKind> {
            match s {
                $($word => Some(TokenKind::$kind),)*
                _ => None,
            }
        }
    };
}

impl TokenKind {
    keywords! {
        "let" => Let,
        "fn" => Fn,
        "if" => If,
        "else" => Else,
        "for" => For,
        "in" => In,
        "while" => While,
        "break" => Break,
        "continue" => Continue,
        "match" => Match,
        "return" => Return,
        "assert" => Assert,
        "try" => Try,
        "catch" => Catch,
        "pipeline" => Pipeline,
        "import" => Import,
        "true" => True,
        "false" => False,
        "nil" => Nil,
        // JavaScript's spelling of nil.
        "null" => Nil,
        "yield" => Yield,
        "enum" => Enum,
        "struct" => Struct,
        "async" => Async,
        "await" => Await,
        "trait" => Trait,
        "impl" => Impl,
        "const" => Const,
        "with" => With,
        "then" => Then,
        "unless" => Unless,
        "guard" => Guard,
        "do" => Do,
        "end" => End,
        "when" => When,
        "defer" => Defer,
        "as" => As,
        "stage" => Stage,
        "parallel" => Parallel,
        "not" => Not,
        "from" => From,
        "given" => Given,
        "otherwise" => Otherwise,
        "retry" => Retry,
        "where" => Where,
        "into" => Into,
        "and" => And,
        "or" => Or,
    }
}

impl fmt::Display for TokenKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            TokenKind::Int(n) => write!(f, "{n}"),
            TokenKind::Float(v) => write!(f, "{v}"),
            TokenKind::Str(s) => write!(f, "\"{s}\""),
            TokenKind::DnaLit(s) => write!(f, "dna\"{s}\""),
            TokenKind::RnaLit(s) => write!(f, "rna\"{s}\""),
            TokenKind::ProteinLit(s) => write!(f, "protein\"{s}\""),
            TokenKind::QualLit(s) => write!(f, "qual\"{s}\""),
            TokenKind::Ident(s) => write!(f, "{s}"),
            TokenKind::Let => write!(f, "let"),
            TokenKind::Fn => write!(f, "fn"),
            TokenKind::If => write!(f, "if"),
            TokenKind::Else => write!(f, "else"),
            TokenKind::For => write!(f, "for"),
            TokenKind::In => write!(f, "in"),
            TokenKind::While => write!(f, "while"),
            TokenKind::Break => write!(f, "break"),
            TokenKind::Continue => write!(f, "continue"),
            TokenKind::Match => write!(f, "match"),
            TokenKind::Return => write!(f, "return"),
            TokenKind::Assert => write!(f, "assert"),
            TokenKind::Try => write!(f, "try"),
            TokenKind::Catch => write!(f, "catch"),
            TokenKind::Pipeline => write!(f, "pipeline"),
            TokenKind::Import => write!(f, "import"),
            TokenKind::True => write!(f, "true"),
            TokenKind::False => write!(f, "false"),
            TokenKind::Nil => write!(f, "nil"),
            TokenKind::Yield => write!(f, "yield"),
            TokenKind::Enum => write!(f, "enum"),
            TokenKind::Struct => write!(f, "struct"),
            TokenKind::Async => write!(f, "async"),
            TokenKind::Await => write!(f, "await"),
            TokenKind::Trait => write!(f, "trait"),
            TokenKind::Impl => write!(f, "impl"),
            TokenKind::Const => write!(f, "const"),
            TokenKind::With => write!(f, "with"),
            TokenKind::Then => write!(f, "then"),
            TokenKind::Unless => write!(f, "unless"),
            TokenKind::Guard => write!(f, "guard"),
            TokenKind::Do => write!(f, "do"),
            TokenKind::End => write!(f, "end"),
            TokenKind::When => write!(f, "when"),
            TokenKind::Defer => write!(f, "defer"),
            TokenKind::As => write!(f, "as"),
            TokenKind::Stage => write!(f, "stage"),
            TokenKind::Parallel => write!(f, "parallel"),
            TokenKind::Not => write!(f, "not"),
            TokenKind::From => write!(f, "from"),
            TokenKind::Given => write!(f, "given"),
            TokenKind::Otherwise => write!(f, "otherwise"),
            TokenKind::Retry => write!(f, "retry"),
            TokenKind::Where => write!(f, "where"),
            TokenKind::Into => write!(f, "into"),
            TokenKind::RegexLit(pat, flags) => write!(f, "/{pat}/{flags}"),
            TokenKind::DocComment(s) => write!(f, "##{s}"),
            TokenKind::Comment { text, .. } => write!(f, "#{text}"),
            TokenKind::FStr(s) => write!(f, "f\"{s}\""),
            TokenKind::DotDot => write!(f, ".."),
            TokenKind::DotDotEq => write!(f, "..="),
            TokenKind::DotDotDot => write!(f, "..."),
            TokenKind::Plus => write!(f, "+"),
            TokenKind::Minus => write!(f, "-"),
            TokenKind::Star => write!(f, "*"),
            TokenKind::StarStar => write!(f, "**"),
            TokenKind::Slash => write!(f, "/"),
            TokenKind::Percent => write!(f, "%"),
            TokenKind::PlusPlus => write!(f, "++"),
            TokenKind::PlusEq => write!(f, "+="),
            TokenKind::MinusEq => write!(f, "-="),
            TokenKind::StarEq => write!(f, "*="),
            TokenKind::SlashEq => write!(f, "/="),
            TokenKind::QuestionQuestion => write!(f, "??"),
            TokenKind::QuestionDot => write!(f, "?."),
            TokenKind::QuestionEq => write!(f, "?="),
            TokenKind::HashLBrace => write!(f, "#{{"),
            TokenKind::At => write!(f, "@"),
            TokenKind::EqEq => write!(f, "=="),
            TokenKind::Neq => write!(f, "!="),
            TokenKind::Lt => write!(f, "<"),
            TokenKind::Gt => write!(f, ">"),
            TokenKind::Le => write!(f, "<="),
            TokenKind::Ge => write!(f, ">="),
            TokenKind::Amp => write!(f, "&"),
            TokenKind::And => write!(f, "&&"),
            TokenKind::Or => write!(f, "||"),
            TokenKind::Bang => write!(f, "!"),
            TokenKind::Caret => write!(f, "^"),
            TokenKind::Shl => write!(f, "<<"),
            TokenKind::Shr => write!(f, ">>"),
            TokenKind::Eq => write!(f, "="),
            TokenKind::PipeOp => write!(f, "|>"),
            TokenKind::TapPipe => write!(f, "|>>"),
            TokenKind::Tilde => write!(f, "~"),
            TokenKind::Dot => write!(f, "."),
            TokenKind::Colon => write!(f, ":"),
            TokenKind::Comma => write!(f, ","),
            TokenKind::Arrow => write!(f, "->"),
            TokenKind::FatArrow => write!(f, "=>"),
            TokenKind::LParen => write!(f, "("),
            TokenKind::RParen => write!(f, ")"),
            TokenKind::LBrace => write!(f, "{{"),
            TokenKind::RBrace => write!(f, "}}"),
            TokenKind::LBracket => write!(f, "["),
            TokenKind::RBracket => write!(f, "]"),
            TokenKind::Bar => write!(f, "|"),
            TokenKind::Newline => write!(f, "\\n"),
            TokenKind::Eof => write!(f, "EOF"),
        }
    }
}

#[cfg(test)]
mod keyword_tests {
    use super::TokenKind;

    #[test]
    fn the_list_and_the_lexer_agree() {
        assert!(TokenKind::KEYWORDS.len() > 40);
        for word in TokenKind::KEYWORDS {
            assert!(TokenKind::keyword_from_str(word).is_some(), "{word}");
        }
        for word in ["let", "unless", "guard", "when", "pipeline", "otherwise"] {
            assert!(TokenKind::KEYWORDS.contains(&word), "{word}");
        }
        assert!(TokenKind::keyword_from_str("println").is_none());
        let mut sorted: Vec<&str> = TokenKind::KEYWORDS.to_vec();
        sorted.sort_unstable();
        sorted.dedup();
        assert_eq!(
            sorted.len(),
            TokenKind::KEYWORDS.len(),
            "a word is listed twice"
        );
    }
}
