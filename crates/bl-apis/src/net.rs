//! How BioLang reaches the network: every HTTP agent it makes comes from here.
//!
//! # Proxies
//!
//! Read once from the environment, in the usual spellings (lower case is
//! looked at first, then upper case):
//!
//! - an `https://` address goes through `https_proxy`, else `all_proxy`, else
//!   `http_proxy` (kept as the last resort because earlier releases sent
//!   everything through it);
//! - an `http://` address goes through `http_proxy`, else `all_proxy`.
//!
//! Only `http://` proxies (or a bare `host:port`) are supported. A value with
//! any other scheme (`https://`, `socks5://`) is skipped with a warning on
//! stderr, once, and the next variable in the list is tried.
//!
//! `no_proxy` lists the hosts to reach directly, separated by commas or
//! spaces:
//!
//! - `*` alone means every host;
//! - `example.org` and `.example.org` both match `example.org` itself and
//!   every name under it (`ftp.example.org`), but not `badexample.org`;
//! - `host:8080` matches that host on port 8080 only;
//! - an IP address matches itself (`[::1]` and `::1` are both accepted), and
//!   `10.0.0.0/8` style blocks match every address in them.
//!
//! A loopback address (`localhost`, `127.0.0.0/8`, `::1`) is always reached
//! directly: a proxy elsewhere cannot reach the machine's own services.
//!
//! # Certificates
//!
//! TLS (rustls; no OpenSSL anywhere) trusts the Mozilla roots compiled into
//! `bl` and, in addition, the operating system's trust store, so a network
//! whose TLS-inspecting proxy has its certificate installed in the system
//! works without further setup. `SSL_CERT_FILE` (a PEM bundle) and
//! `SSL_CERT_DIR` follow the OpenSSL convention: when either is set, it is
//! read instead of the system store, and still in addition to the compiled-in
//! roots.

use std::net::IpAddr;
use std::sync::{Arc, OnceLock};

/// A set of agents, one per way out (direct, through the `http://` proxy,
/// through the `https://` proxy), that picks the right one for each address.
/// Built by [`agent`]; cheap to clone.
#[derive(Clone)]
pub struct Agent {
    direct: ureq::Agent,
    /// For `http://` addresses, when a proxy is set for them.
    http: Option<ureq::Agent>,
    /// For `https://` addresses, when a proxy is set for them.
    https: Option<ureq::Agent>,
    no_proxy: Arc<NoProxy>,
}

impl Agent {
    /// The agent a request to `url` goes out through.
    pub fn for_url(&self, url: &str) -> &ureq::Agent {
        let Some((scheme, host, port)) = split_url(url) else {
            return &self.direct;
        };
        let proxied = if scheme.eq_ignore_ascii_case("https") {
            self.https.as_ref()
        } else {
            self.http.as_ref()
        };
        match proxied {
            Some(agent) if !self.no_proxy.bypasses(&host, port) => agent,
            _ => &self.direct,
        }
    }

    pub fn request(&self, method: &str, url: &str) -> ureq::Request {
        self.for_url(url).request(method, url)
    }

    pub fn get(&self, url: &str) -> ureq::Request {
        self.for_url(url).get(url)
    }

    pub fn head(&self, url: &str) -> ureq::Request {
        self.for_url(url).head(url)
    }

    pub fn post(&self, url: &str) -> ureq::Request {
        self.for_url(url).post(url)
    }

    pub fn put(&self, url: &str) -> ureq::Request {
        self.for_url(url).put(url)
    }

    pub fn delete(&self, url: &str) -> ureq::Request {
        self.for_url(url).delete(url)
    }
}

/// An [`Agent`] configured by `configure`, which is given a builder that
/// already has the certificates and the proxy (if any) for one way out, and
/// is called once for each.
pub fn agent(configure: impl Fn(ureq::AgentBuilder) -> ureq::AgentBuilder) -> Agent {
    agent_with(settings(), configure)
}

fn agent_with(
    settings: &ProxySettings,
    configure: impl Fn(ureq::AgentBuilder) -> ureq::AgentBuilder,
) -> Agent {
    let build = |proxy: Option<&ureq::Proxy>| {
        let mut builder = builder();
        if let Some(proxy) = proxy {
            builder = builder.proxy(proxy.clone());
        }
        configure(builder).build()
    };
    let direct = build(None);
    let http = settings.http.as_ref().map(|proxy| build(Some(proxy)));
    let https = match (&settings.https, &settings.http, &http) {
        // The same proxy for both: one agent, and one connection pool.
        (Some(https), Some(plain), Some(agent)) if https == plain => Some(agent.clone()),
        (Some(https), _, _) => Some(build(Some(https))),
        (None, _, _) => None,
    };
    Agent {
        direct,
        http,
        https,
        no_proxy: settings.no_proxy.clone(),
    }
}

/// A builder with BioLang's certificates and nothing else set. Use [`agent`]
/// rather than this, unless the proxy is deliberately not wanted.
pub fn builder() -> ureq::AgentBuilder {
    ureq::AgentBuilder::new().tls_config(tls_config())
}

// ── Proxy settings ────────────────────────────────────────────────────────

/// The proxies and exceptions the environment asks for.
pub(crate) struct ProxySettings {
    http: Option<ureq::Proxy>,
    https: Option<ureq::Proxy>,
    no_proxy: Arc<NoProxy>,
}

/// Read from the environment once, on first use.
fn settings() -> &'static ProxySettings {
    static SETTINGS: OnceLock<ProxySettings> = OnceLock::new();
    SETTINGS.get_or_init(|| {
        let env = |name: &str| std::env::var(name).ok();
        ProxySettings::from_lookup(&env, &mut |warning| eprintln!("warning: {warning}"))
    })
}

impl ProxySettings {
    /// The settings `lookup` (an environment) describes. Each problem with a
    /// value is passed to `warn`, once.
    pub(crate) fn from_lookup(
        lookup: &dyn Fn(&str) -> Option<String>,
        warn: &mut dyn FnMut(String),
    ) -> Self {
        let mut warned = Vec::new();
        let mut first = |names: &[&str], warn: &mut dyn FnMut(String)| {
            for name in names {
                for spelling in [name.to_ascii_lowercase(), name.to_ascii_uppercase()] {
                    let Some(value) = lookup(&spelling).filter(|v| !v.trim().is_empty()) else {
                        continue;
                    };
                    match parse_proxy(value.trim()) {
                        Ok(proxy) => return Some(proxy),
                        Err(why) => {
                            if !warned.contains(&spelling) {
                                warn(format!("{spelling} is ignored: {why}"));
                                warned.push(spelling);
                            }
                        }
                    }
                }
            }
            None
        };
        let https = first(&["https_proxy", "all_proxy", "http_proxy"], warn);
        let http = first(&["http_proxy", "all_proxy"], warn);
        let no_proxy = lookup("no_proxy")
            .filter(|v| !v.trim().is_empty())
            .or_else(|| lookup("NO_PROXY"))
            .map(|v| NoProxy::parse(&v))
            .unwrap_or_default();
        ProxySettings {
            http,
            https,
            no_proxy: Arc::new(no_proxy),
        }
    }
}

/// The proxy a variable's value names, or why it cannot be used.
fn parse_proxy(value: &str) -> Result<ureq::Proxy, String> {
    if let Some((scheme, _)) = value.split_once("://") {
        if !scheme.eq_ignore_ascii_case("http") {
            return Err(format!(
                "'{scheme}://' proxies are not supported; give an http:// proxy (the scheme is how BioLang talks to the proxy, not the sites behind it)"
            ));
        }
    }
    ureq::Proxy::new(value).map_err(|error| format!("'{value}' is not a proxy address ({error})"))
}

/// The hosts `no_proxy` says to reach directly.
#[derive(Debug, Default, PartialEq)]
pub(crate) struct NoProxy {
    /// `*`: every host.
    all: bool,
    rules: Vec<NoProxyRule>,
}

#[derive(Debug, PartialEq)]
enum NoProxyRule {
    /// A name and everything under it, on any port or on one.
    Domain { name: String, port: Option<u16> },
    /// One address, on any port or on one.
    Address { ip: IpAddr, port: Option<u16> },
    /// A block of addresses: `10.0.0.0/8`.
    Block { network: IpAddr, prefix: u8 },
}

impl NoProxy {
    pub(crate) fn parse(value: &str) -> Self {
        let mut no_proxy = NoProxy::default();
        for entry in value
            .split(|c: char| c == ',' || c.is_whitespace())
            .map(str::trim)
            .filter(|entry| !entry.is_empty())
        {
            if entry == "*" {
                no_proxy.all = true;
                continue;
            }
            if let Some(rule) = NoProxyRule::parse(entry) {
                no_proxy.rules.push(rule);
            }
        }
        no_proxy
    }

    /// Whether a request to `host` (a name or an address, without brackets)
    /// on `port` goes direct.
    pub(crate) fn bypasses(&self, host: &str, port: u16) -> bool {
        let host = host.trim_end_matches('.').to_ascii_lowercase();
        let ip: Option<IpAddr> = host.parse().ok();
        if host == "localhost"
            || host.ends_with(".localhost")
            || ip.is_some_and(|ip| ip.is_loopback())
        {
            return true;
        }
        if self.all {
            return true;
        }
        self.rules.iter().any(|rule| match rule {
            NoProxyRule::Domain { name, port: only } => {
                only.is_none_or(|only| only == port)
                    && (host == *name
                        || host
                            .strip_suffix(name.as_str())
                            .is_some_and(|rest| rest.ends_with('.')))
            }
            NoProxyRule::Address {
                ip: rule_ip,
                port: only,
            } => only.is_none_or(|only| only == port) && ip == Some(*rule_ip),
            NoProxyRule::Block { network, prefix } => {
                ip.is_some_and(|ip| in_block(ip, *network, *prefix))
            }
        })
    }
}

impl NoProxyRule {
    fn parse(entry: &str) -> Option<Self> {
        let entry = entry.to_ascii_lowercase();
        // An address block.
        if let Some((network, prefix)) = entry.split_once('/') {
            let network: IpAddr = network.trim_matches(['[', ']']).parse().ok()?;
            let prefix: u8 = prefix.parse().ok()?;
            let bits = if network.is_ipv4() { 32 } else { 128 };
            return (prefix <= bits).then_some(NoProxyRule::Block { network, prefix });
        }
        // `[v6]` or `[v6]:port`.
        if let Some(rest) = entry.strip_prefix('[') {
            let (address, after) = rest.split_once(']')?;
            let ip: IpAddr = address.parse().ok()?;
            let port = match after.strip_prefix(':') {
                Some(port) => Some(port.parse().ok()?),
                None if after.is_empty() => None,
                None => return None,
            };
            return Some(NoProxyRule::Address { ip, port });
        }
        // A bare address (an IPv6 one has several colons and no port).
        if let Ok(ip) = entry.parse::<IpAddr>() {
            return Some(NoProxyRule::Address { ip, port: None });
        }
        let (name, port) = match entry.rsplit_once(':') {
            Some((name, port)) => (name, Some(port.parse().ok()?)),
            None => (entry.as_str(), None),
        };
        if let Ok(ip) = name.parse::<IpAddr>() {
            return Some(NoProxyRule::Address { ip, port });
        }
        // `.example.org`, `*.example.org` and `example.org` mean the same.
        let name = name
            .trim_start_matches('*')
            .trim_start_matches('.')
            .trim_end_matches('.');
        (!name.is_empty()).then(|| NoProxyRule::Domain {
            name: name.to_string(),
            port,
        })
    }
}

/// Whether `ip` is in the block `network/prefix`.
fn in_block(ip: IpAddr, network: IpAddr, prefix: u8) -> bool {
    match (ip, network) {
        (IpAddr::V4(ip), IpAddr::V4(network)) => {
            let mask = u32::MAX.checked_shl(32 - u32::from(prefix)).unwrap_or(0);
            u32::from(ip) & mask == u32::from(network) & mask
        }
        (IpAddr::V6(ip), IpAddr::V6(network)) => {
            let mask = u128::MAX.checked_shl(128 - u32::from(prefix)).unwrap_or(0);
            u128::from(ip) & mask == u128::from(network) & mask
        }
        _ => false,
    }
}

/// The scheme, host (without brackets) and port of an address, the port
/// filled in from the scheme when it is not written.
fn split_url(url: &str) -> Option<(String, String, u16)> {
    let (scheme, rest) = url.split_once("://")?;
    let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let authority = &rest[..end];
    let authority = authority
        .rsplit_once('@')
        .map_or(authority, |(_, host)| host);
    let default_port = match scheme.to_ascii_lowercase().as_str() {
        "https" => 443,
        _ => 80,
    };
    let (host, port) = if let Some(rest) = authority.strip_prefix('[') {
        let (host, after) = rest.split_once(']')?;
        let port = after.strip_prefix(':').and_then(|p| p.parse().ok());
        (host, port)
    } else {
        match authority.rsplit_once(':') {
            Some((host, port)) => (host, port.parse().ok()),
            None => (authority, None),
        }
    };
    Some((
        scheme.to_string(),
        host.to_string(),
        port.unwrap_or(default_port),
    ))
}

// ── Certificates ──────────────────────────────────────────────────────────

/// The TLS stack the agents use, for callers that open their own TLS
/// connections (email() over SMTP) without a second copy of it.
pub use rustls;

/// The TLS configuration every agent shares: built once, on first use, as
/// loading the system store takes a moment. Public so other connections
/// (SMTP in bl-runtime) check certificates the same way.
pub fn tls_config() -> Arc<rustls::ClientConfig> {
    static CONFIG: OnceLock<Arc<rustls::ClientConfig>> = OnceLock::new();
    CONFIG
        .get_or_init(|| {
            let roots = root_store(rustls_native_certs::load_native_certs().certs);
            // ring, as ureq itself uses, named rather than left to the
            // process default so no other crate's choice can change it.
            // rustls now steers new code to aws-lc-rs (for post-quantum key
            // exchange), which needs a C toolchain and CMake to build; ring
            // keeps the release builds as they are.
            #[allow(deprecated)]
            let config = rustls::ClientConfig::builder_with_provider(
                rustls::crypto::ring::default_provider().into(),
            )
            .with_protocol_versions(&[&rustls::version::TLS12, &rustls::version::TLS13])
            .expect("ring supports TLS 1.2 and 1.3")
            .with_root_certificates(roots)
            .with_no_client_auth();
            Arc::new(config)
        })
        .clone()
}

/// The compiled-in Mozilla roots plus `extra`: the system's, or those
/// `SSL_CERT_FILE` / `SSL_CERT_DIR` name. A certificate that cannot be parsed
/// is skipped rather than failing every connection.
fn root_store(extra: Vec<rustls::pki_types::CertificateDer<'static>>) -> rustls::RootCertStore {
    let mut roots = rustls::RootCertStore {
        roots: webpki_roots::TLS_SERVER_ROOTS.to_vec(),
    };
    roots.add_parsable_certificates(extra);
    roots
}

#[cfg(test)]
mod tests {
    use super::*;

    fn settings_from(vars: &[(&str, &str)]) -> (ProxySettings, Vec<String>) {
        let vars: Vec<(String, String)> = vars
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect();
        let lookup = move |name: &str| {
            vars.iter()
                .find(|(key, _)| key == name)
                .map(|(_, value)| value.clone())
        };
        let mut warnings = Vec::new();
        let settings = ProxySettings::from_lookup(&lookup, &mut |w| warnings.push(w));
        (settings, warnings)
    }

    fn proxy(address: &str) -> Option<ureq::Proxy> {
        Some(ureq::Proxy::new(address).unwrap())
    }

    #[test]
    fn each_scheme_takes_its_own_proxy_then_all_proxy() {
        let (settings, _) = settings_from(&[
            ("HTTPS_PROXY", "http://secure:1"),
            ("http_proxy", "http://plain:2"),
            ("ALL_PROXY", "http://every:3"),
        ]);
        assert_eq!(settings.https, proxy("http://secure:1"));
        assert_eq!(settings.http, proxy("http://plain:2"));

        let (settings, _) = settings_from(&[("all_proxy", "http://every:3")]);
        assert_eq!(settings.https, proxy("http://every:3"));
        assert_eq!(settings.http, proxy("http://every:3"));

        // HTTP_PROXY alone still carries https traffic, as it always has.
        let (settings, _) = settings_from(&[("HTTP_PROXY", "proxy.local:8080")]);
        assert_eq!(settings.https, proxy("proxy.local:8080"));
    }

    #[test]
    fn an_unsupported_proxy_scheme_is_warned_about_and_skipped() {
        let (settings, warnings) = settings_from(&[
            ("HTTPS_PROXY", "socks5://tunnel:1080"),
            ("HTTP_PROXY", "http://plain:2"),
        ]);
        assert_eq!(settings.https, proxy("http://plain:2"));
        assert_eq!(warnings.len(), 1, "{warnings:?}");
        assert!(warnings[0].contains("HTTPS_PROXY"), "{warnings:?}");
        assert!(warnings[0].contains("socks5://"), "{warnings:?}");

        let (settings, warnings) = settings_from(&[("all_proxy", "https://tls-proxy:443")]);
        assert_eq!(settings.https, None);
        assert_eq!(settings.http, None);
        // Looked at for both schemes, reported once.
        assert_eq!(warnings.len(), 1, "{warnings:?}");
    }

    #[test]
    fn no_proxy_matches_a_domain_and_the_names_under_it() {
        let rules = NoProxy::parse(".internal.org, example.com");
        assert!(rules.bypasses("internal.org", 443));
        assert!(rules.bypasses("db.internal.org", 443));
        assert!(rules.bypasses("example.com", 80));
        assert!(rules.bypasses("WWW.Example.COM", 80));
        assert!(!rules.bypasses("badexample.com", 80));
        assert!(!rules.bypasses("example.com.evil.net", 80));
        assert!(!rules.bypasses("eutils.ncbi.nlm.nih.gov", 443));
    }

    #[test]
    fn no_proxy_honours_a_port_addresses_blocks_and_the_wildcard() {
        let rules = NoProxy::parse("cache.lab:8080 10.0.0.0/8,192.168.1.5,[fd00::1]:3128,::2");
        assert!(rules.bypasses("cache.lab", 8080));
        assert!(!rules.bypasses("cache.lab", 443));
        assert!(rules.bypasses("10.20.30.40", 443));
        assert!(!rules.bypasses("11.0.0.1", 443));
        assert!(rules.bypasses("192.168.1.5", 80));
        assert!(!rules.bypasses("192.168.1.6", 80));
        assert!(rules.bypasses("fd00::1", 3128));
        assert!(!rules.bypasses("fd00::1", 80));
        assert!(rules.bypasses("::2", 80));

        assert!(NoProxy::parse("*").bypasses("anything.org", 443));
        assert!(!NoProxy::default().bypasses("anything.org", 443));
    }

    #[test]
    fn loopback_is_always_reached_directly() {
        let none = NoProxy::default();
        assert!(none.bypasses("localhost", 8080));
        assert!(none.bypasses("127.0.0.1", 8080));
        assert!(none.bypasses("::1", 8080));
    }

    #[test]
    fn a_request_goes_through_the_agent_its_scheme_and_host_call_for() {
        let (settings, _) = settings_from(&[
            ("https_proxy", "http://secure:1"),
            ("no_proxy", "internal.org"),
        ]);
        let agent = agent_with(&settings, |builder| builder);
        let https = agent.https.as_ref().unwrap();
        let picked = |url: &str| agent.for_url(url) as *const ureq::Agent;
        assert_eq!(picked("https://example.com/x"), https as *const _);
        assert_eq!(
            picked("https://user@data.internal.org:8443/x"),
            &agent.direct as *const _
        );
        // No proxy for plain http here.
        assert_eq!(picked("http://example.com/x"), &agent.direct as *const _);
        assert_eq!(picked("not a url"), &agent.direct as *const _);
    }

    #[test]
    fn an_address_is_split_into_scheme_host_and_port() {
        assert_eq!(
            split_url("https://u:p@host.org/a?b"),
            Some(("https".into(), "host.org".into(), 443))
        );
        assert_eq!(
            split_url("http://[::1]:8080/"),
            Some(("http".into(), "::1".into(), 8080))
        );
        assert_eq!(
            split_url("http://host:81"),
            Some(("http".into(), "host".into(), 81))
        );
    }

    #[test]
    fn the_trust_store_keeps_the_bundled_roots_beside_the_extra_ones() {
        let bundled = webpki_roots::TLS_SERVER_ROOTS.len();
        assert!(bundled > 100);
        // An unparsable certificate is skipped, not fatal.
        let junk = rustls::pki_types::CertificateDer::from(vec![1, 2, 3]);
        assert_eq!(root_store(vec![junk]).len(), bundled);
        // And building the shared configuration (which reads the system
        // store) succeeds wherever the tests run.
        let _ = tls_config();
    }
}
