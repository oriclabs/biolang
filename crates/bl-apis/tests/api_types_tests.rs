//! External tests for bl-apis's public error type: Display/Debug impls and
//! edge cases of the ApiError enum.

use bl_apis::error::ApiError;

// =========================================================================
// ApiError tests (moved from error.rs inline tests + new edge cases)
// =========================================================================

mod api_error {
    use super::*;

    #[test]
    fn test_http_error_display() {
        let err = ApiError::Http {
            status: 404,
            url: "https://example.com/api".into(),
            body: "Not Found".into(),
        };
        let msg = err.to_string();
        assert!(msg.contains("404"));
        assert!(msg.contains("example.com"));
        assert!(msg.contains("Not Found"));
    }

    #[test]
    fn test_network_error_display() {
        let err = ApiError::Network("connection refused".into());
        assert_eq!(err.to_string(), "network error: connection refused");
    }

    #[test]
    fn test_parse_error_display() {
        let err = ApiError::Parse {
            context: "NCBI esearch".into(),
            source: "missing idlist".into(),
        };
        let msg = err.to_string();
        assert!(msg.contains("NCBI esearch"));
        assert!(msg.contains("missing idlist"));
    }

    #[test]
    fn test_auth_error_display() {
        let err = ApiError::Auth("invalid API key".into());
        assert!(err.to_string().contains("auth error"));
    }

    #[test]
    fn test_rate_limit_with_retry() {
        let err = ApiError::RateLimit {
            retry_after: Some(60),
        };
        assert!(err.to_string().contains("60s"));
    }

    #[test]
    fn test_rate_limit_without_retry() {
        let err = ApiError::RateLimit { retry_after: None };
        assert_eq!(err.to_string(), "rate limited");
    }

    #[test]
    fn test_error_is_error_trait() {
        let err: Box<dyn std::error::Error> = Box::new(ApiError::Network("test".into()));
        assert!(err.to_string().contains("test"));
    }

    // --- New edge-case tests ---

    #[test]
    fn test_api_error_debug_impl() {
        let err = ApiError::Http {
            status: 500,
            url: "https://api.example.com".into(),
            body: "Internal Server Error".into(),
        };
        let debug = format!("{:?}", err);
        assert!(debug.contains("Http"));
        assert!(debug.contains("500"));
        assert!(debug.contains("Internal Server Error"));
    }

    #[test]
    fn test_http_error_400_bad_request() {
        let err = ApiError::Http {
            status: 400,
            url: "https://api.example.com/query".into(),
            body: "Bad Request".into(),
        };
        let msg = err.to_string();
        assert!(msg.contains("400"));
        assert!(msg.contains("Bad Request"));
    }

    #[test]
    fn test_http_error_401_unauthorized() {
        let err = ApiError::Http {
            status: 401,
            url: "https://api.example.com/secure".into(),
            body: "Unauthorized".into(),
        };
        assert!(err.to_string().contains("401"));
    }

    #[test]
    fn test_http_error_403_forbidden() {
        let err = ApiError::Http {
            status: 403,
            url: "https://api.example.com/admin".into(),
            body: "Forbidden".into(),
        };
        assert!(err.to_string().contains("403"));
    }

    #[test]
    fn test_http_error_500_server() {
        let err = ApiError::Http {
            status: 500,
            url: "https://api.example.com".into(),
            body: "Internal Server Error".into(),
        };
        assert!(err.to_string().contains("500"));
    }

    #[test]
    fn test_http_error_503_unavailable() {
        let err = ApiError::Http {
            status: 503,
            url: "https://api.example.com".into(),
            body: "Service Unavailable".into(),
        };
        assert!(err.to_string().contains("503"));
        assert!(err.to_string().contains("Service Unavailable"));
    }

    #[test]
    fn test_rate_limit_very_large_retry_after() {
        let err = ApiError::RateLimit {
            retry_after: Some(86400),
        };
        assert!(err.to_string().contains("86400s"));
    }

    #[test]
    fn test_parse_error_empty_context() {
        let err = ApiError::Parse {
            context: "".into(),
            source: "something broke".into(),
        };
        let msg = err.to_string();
        assert!(msg.contains("parse error in"));
        assert!(msg.contains("something broke"));
    }

    #[test]
    fn test_network_error_debug() {
        let err = ApiError::Network("DNS resolution failed".into());
        let debug = format!("{:?}", err);
        assert!(debug.contains("Network"));
        assert!(debug.contains("DNS resolution failed"));
    }

    #[test]
    fn test_auth_error_debug() {
        let err = ApiError::Auth("expired token".into());
        let debug = format!("{:?}", err);
        assert!(debug.contains("Auth"));
        assert!(debug.contains("expired token"));
    }

    #[test]
    fn test_rate_limit_debug() {
        let err = ApiError::RateLimit {
            retry_after: Some(30),
        };
        let debug = format!("{:?}", err);
        assert!(debug.contains("RateLimit"));
        assert!(debug.contains("30"));
    }
}
