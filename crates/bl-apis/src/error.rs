use std::fmt;

/// Errors from bioinformatics API calls.
#[derive(Debug)]
pub enum ApiError {
    /// HTTP error with status code.
    Http {
        status: u16,
        url: String,
        body: String,
    },
    /// Network / connection error.
    Network(String),
    /// JSON or text parse error.
    Parse { context: String, source: String },
    /// Authentication failure (missing or invalid key).
    Auth(String),
    /// Rate limit exceeded.
    RateLimit { retry_after: Option<u64> },
    /// The host program refused the request before it was made.
    Denied(String),
    /// An answer that parsed but lacks what the client reads: the service
    /// refused the request (its own message is in `said`) or changed its
    /// format.
    Format {
        service: String,
        what: String,
        missing: Vec<String>,
        said: Option<String>,
    },
}

impl fmt::Display for ApiError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ApiError::Http { status, url, body } => {
                write!(f, "HTTP {status} from {url}: {body}")
            }
            ApiError::Network(msg) => write!(f, "network error: {msg}"),
            ApiError::Parse { context, source } => {
                write!(f, "parse error in {context}: {source}")
            }
            ApiError::Auth(msg) => write!(f, "auth error: {msg}"),
            ApiError::Denied(msg) => write!(f, "{msg}"),
            ApiError::Format {
                service,
                what,
                said: Some(said),
                ..
            } => write!(f, "{service} returned no {what}: {said}"),
            ApiError::Format {
                service,
                what,
                missing,
                said: None,
            } => write!(
                f,
                "{service}'s answer for {what} has no {}. The service may have changed \
                 its format; a newer BioLang may read it.",
                missing.join(", ")
            ),
            ApiError::RateLimit { retry_after } => {
                if let Some(secs) = retry_after {
                    write!(f, "rate limited, retry after {secs}s")
                } else {
                    write!(f, "rate limited")
                }
            }
        }
    }
}

impl std::error::Error for ApiError {}

/// Convenience alias.
pub type Result<T> = std::result::Result<T, ApiError>;
