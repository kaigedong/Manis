use std::fmt;
use std::net::IpAddr;
use std::time::Duration;

use crate::MihomoError;

const DEFAULT_BASE_URL: &str = "http://127.0.0.1:9090";
const DEFAULT_CONNECT_TIMEOUT: Duration = Duration::from_secs(2);
const DEFAULT_READ_TIMEOUT: Duration = Duration::from_secs(5);

#[derive(Clone)]
pub struct ControllerConfig {
    base_url: String,
    host: String,
    authority: String,
    port: u16,
    secret: Option<String>,
    connect_timeout: Duration,
    read_timeout: Duration,
}

impl ControllerConfig {
    /// Validates and normalizes a plaintext HTTP Mihomo controller base URL.
    ///
    /// # Errors
    ///
    /// Returns an error when the URL is not `http://`, does not point to a loopback host, omits an
    /// explicit port, includes userinfo, or includes any path, query, or fragment component.
    pub fn new(base_url: impl AsRef<str>) -> Result<Self, MihomoError> {
        let parsed = ParsedBaseUrl::parse(base_url.as_ref())?;
        Ok(Self {
            base_url: parsed.base_url,
            host: parsed.host,
            authority: parsed.authority,
            port: parsed.port,
            secret: None,
            connect_timeout: DEFAULT_CONNECT_TIMEOUT,
            read_timeout: DEFAULT_READ_TIMEOUT,
        })
    }

    #[must_use]
    pub fn with_secret(mut self, secret: impl Into<String>) -> Self {
        let secret = secret.into();
        self.secret = if secret.is_empty() {
            None
        } else {
            Some(secret)
        };
        self
    }

    #[must_use]
    pub fn with_timeouts(mut self, connect_timeout: Duration, read_timeout: Duration) -> Self {
        self.connect_timeout = connect_timeout;
        self.read_timeout = read_timeout;
        self
    }

    #[must_use]
    pub fn base_url(&self) -> &str {
        &self.base_url
    }

    #[must_use]
    pub fn host(&self) -> &str {
        &self.host
    }

    #[must_use]
    pub fn authority(&self) -> &str {
        &self.authority
    }

    #[must_use]
    pub fn port(&self) -> u16 {
        self.port
    }

    #[must_use]
    pub fn secret(&self) -> Option<&str> {
        self.secret.as_deref()
    }

    #[must_use]
    pub fn connect_timeout(&self) -> Duration {
        self.connect_timeout
    }

    #[must_use]
    pub fn read_timeout(&self) -> Duration {
        self.read_timeout
    }
}

impl Default for ControllerConfig {
    fn default() -> Self {
        Self {
            base_url: DEFAULT_BASE_URL.to_owned(),
            host: "127.0.0.1".to_owned(),
            authority: "127.0.0.1:9090".to_owned(),
            port: 9090,
            secret: None,
            connect_timeout: DEFAULT_CONNECT_TIMEOUT,
            read_timeout: DEFAULT_READ_TIMEOUT,
        }
    }
}

impl fmt::Debug for ControllerConfig {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("ControllerConfig")
            .field("base_url", &self.base_url)
            .field("host", &self.host)
            .field("authority", &self.authority)
            .field("port", &self.port)
            .field("secret", &self.secret.as_ref().map(|_secret| "<redacted>"))
            .field("connect_timeout", &self.connect_timeout)
            .field("read_timeout", &self.read_timeout)
            .finish()
    }
}

struct ParsedBaseUrl {
    base_url: String,
    host: String,
    authority: String,
    port: u16,
}

impl ParsedBaseUrl {
    fn parse(input: &str) -> Result<Self, MihomoError> {
        if input.starts_with("https://") {
            return Err(MihomoError::InvalidConfig(
                "HTTPS controller URLs are not supported by the std transport".to_owned(),
            ));
        }

        let Some(raw_authority) = input.strip_prefix("http://") else {
            return Err(MihomoError::InvalidConfig(
                "controller URL must start with http://".to_owned(),
            ));
        };

        if raw_authority.is_empty() {
            return Err(MihomoError::InvalidConfig(
                "controller URL must include host and port".to_owned(),
            ));
        }

        if raw_authority.contains(['/', '?', '#']) {
            return Err(MihomoError::InvalidConfig(
                "controller URL must not include path, query, or fragment".to_owned(),
            ));
        }

        if raw_authority.contains('@') {
            return Err(MihomoError::InvalidConfig(
                "controller URL must not include userinfo".to_owned(),
            ));
        }

        let parsed = url::Url::parse(input).map_err(|_| {
            MihomoError::InvalidConfig(
                "controller URL must include a valid host and explicit port".to_owned(),
            )
        })?;
        // `url::Url` strips default port 80 from `.port()`, so check the raw authority for an
        // explicit `:port` suffix before falling back to `port_or_known_default()`.
        let explicit_port = raw_authority
            .rsplit_once(':')
            .and_then(|(head, port_part)| {
                (!head.is_empty() && (!head.contains(':') || head.ends_with(']')))
                    .then(|| port_part.parse::<u16>().ok())
                    .flatten()
            })
            .ok_or_else(|| {
                MihomoError::InvalidConfig(
                    "controller URL must include an explicit port".to_owned(),
                )
            })?;
        if explicit_port == 0 {
            return Err(MihomoError::InvalidConfig(
                "controller port must be greater than zero".to_owned(),
            ));
        }
        let Some(host_parsed) = parsed.host() else {
            return Err(MihomoError::InvalidConfig(
                "controller host must not be empty".to_owned(),
            ));
        };
        let (host, normalized_authority) = match host_parsed {
            url::Host::Ipv6(addr) => {
                let s = addr.to_string();
                (s.clone(), format!("[{s}]:{explicit_port}"))
            }
            url::Host::Ipv4(addr) => {
                let s = addr.to_string();
                (s.clone(), format!("{s}:{explicit_port}"))
            }
            url::Host::Domain(domain) => (domain.to_owned(), format!("{domain}:{explicit_port}")),
        };
        if !is_loopback_host(&host) {
            return Err(MihomoError::InvalidConfig(
                "plaintext HTTP controllers are restricted to localhost and loopback IP addresses"
                    .to_owned(),
            ));
        }
        let base_url = format!("http://{normalized_authority}");

        Ok(Self {
            base_url,
            host,
            authority: normalized_authority,
            port: explicit_port,
        })
    }
}

fn is_loopback_host(host: &str) -> bool {
    host.eq_ignore_ascii_case("localhost")
        || host
            .parse::<IpAddr>()
            .is_ok_and(|address| address.is_loopback())
}
