use std::fmt;

use manis_profile::{Profile, SecretUrl, VlessProxy};

pub const MAX_SUBSCRIPTION_BYTES: usize = 16 * 1024;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SourceKind {
    HttpSubscription,
    HttpsSubscription,
    SingleNode,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SourceNodePreview {
    pub name: String,
    pub protocol: &'static str,
    pub endpoint: String,
    pub detail: SourceNodeDetail,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SourceNodeDetail {
    SingleNode,
    Vless {
        security: SourceNodeSecurity,
        transport: Option<&'static str>,
    },
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SourceNodeSecurity {
    Unspecified,
    Tls,
    Reality,
    None,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SubscriptionPreview {
    pub kind: SourceKind,
    pub nodes: Vec<SourceNodePreview>,
}

#[derive(Clone, Eq, PartialEq)]
pub struct SingleNodeSource {
    value: String,
    preview: SourceNodePreview,
}

impl fmt::Debug for SingleNodeSource {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("SingleNodeSource(<redacted>)")
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SubscriptionInputError {
    Empty,
    UnsupportedSource,
    TooLong,
    InvalidPreset,
    InvalidVless,
    InvalidSingleNode,
}

impl fmt::Display for SubscriptionInputError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::Empty => "enter a subscription URL or single-node share link",
            Self::UnsupportedSource => {
                "unsupported source; expected an HTTP/HTTPS subscription or single-node share link"
            }
            Self::TooLong => "source URL exceeds the supported length",
            Self::InvalidPreset => "subscription URL is valid but its default profile is not",
            Self::InvalidVless | Self::InvalidSingleNode => "single-node share link is invalid",
        })
    }
}

/// # Errors
///
/// Returns an error if validation, runtime I/O, or persistence fails.
pub fn validate_subscription_preview(
    input: &str,
) -> Result<SubscriptionPreview, SubscriptionInputError> {
    if input.is_empty() {
        return Err(SubscriptionInputError::Empty);
    }
    if input.len() > MAX_SUBSCRIPTION_BYTES {
        return Err(SubscriptionInputError::TooLong);
    }
    let subscription = SecretUrl::parse_subscription(input)
        .map_err(|_error| SubscriptionInputError::UnsupportedSource)?;
    Profile::qx_default(subscription).map_err(|_error| SubscriptionInputError::InvalidPreset)?;
    Ok(SubscriptionPreview {
        kind: if input.starts_with("https://") {
            SourceKind::HttpsSubscription
        } else {
            SourceKind::HttpSubscription
        },
        nodes: Vec::new(),
    })
}

/// # Errors
///
/// Returns an error if validation, runtime I/O, or persistence fails.
pub fn validate_single_node_preview(
    input: &str,
) -> Result<SubscriptionPreview, SubscriptionInputError> {
    SingleNodeSource::parse(input).map(SingleNodeSource::into_preview)
}

impl SingleNodeSource {
    /// # Errors
    ///
    /// Returns an error if validation, runtime I/O, or persistence fails.
    pub fn parse(input: &str) -> Result<Self, SubscriptionInputError> {
        let preview = if input.starts_with("vless://") {
            let parsed = VlessProxy::parse_share_link(input)
                .map_err(|_error| SubscriptionInputError::InvalidVless)?;
            preview_from_vless(&parsed)
        } else {
            parse_generic_single_node(input)?
        };
        Ok(Self {
            value: input.to_owned(),
            preview,
        })
    }

    #[must_use]
    pub fn preview(&self) -> &SourceNodePreview {
        &self.preview
    }

    pub fn expose_to<T>(&self, use_value: impl FnOnce(&str) -> T) -> T {
        use_value(&self.value)
    }

    /// # Errors
    ///
    /// Returns an error if validation, runtime I/O, or persistence fails.
    pub fn input_with_name(input: &str, name: &str) -> Result<String, SubscriptionInputError> {
        const UNRESERVED: &percent_encoding::AsciiSet = &percent_encoding::NON_ALPHANUMERIC
            .remove(b'-')
            .remove(b'.')
            .remove(b'_')
            .remove(b'~');
        let name = name.trim();
        if name.is_empty() || name.len() > 96 || name.chars().any(char::is_control) {
            return Err(SubscriptionInputError::InvalidVless);
        }
        Self::parse(input)?;
        if input.starts_with("vmess://") || input.starts_with("ssr://") {
            return Ok(input.to_owned());
        }
        let base = input
            .split_once('#')
            .map_or(input, |(base, _fragment)| base);
        let encoded = percent_encoding::utf8_percent_encode(name, UNRESERVED);
        let renamed = format!("{base}#{encoded}");
        Self::parse(&renamed)?;
        Ok(renamed)
    }

    /// Formats a single-node share link for Mihomo's `./single_nodes/<id>.txt` file provider.
    ///
    /// Preserves explicit `support-x25519mlkem768=true|false` query parameters verbatim and
    /// defaults VLESS REALITY links without an explicit flag to `support-x25519mlkem768=true` so
    /// modern Xray-core (`v26.9.9+`) servers work out of the box.
    ///
    /// # Errors
    ///
    /// Returns an error if validation fails.
    pub fn mihomo_runtime_input_with_name(
        input: &str,
        name: &str,
    ) -> Result<String, SubscriptionInputError> {
        let named = Self::input_with_name(input, name)?;
        if named.starts_with("vless://") {
            let parsed = VlessProxy::parse_share_link(&named)
                .map_err(|_error| SubscriptionInputError::InvalidVless)?;
            if parsed.security_label() == "reality"
                && parsed.reality_support_x25519mlkem768().is_none()
            {
                let with_mlkem = append_default_reality_mlkem768(&named);
                Self::parse(&with_mlkem)?;
                return Ok(with_mlkem);
            }
        }
        Ok(named)
    }

    fn into_preview(self) -> SubscriptionPreview {
        SubscriptionPreview {
            kind: SourceKind::SingleNode,
            nodes: vec![self.preview],
        }
    }
}

fn preview_from_vless(proxy: &VlessProxy) -> SourceNodePreview {
    let server = proxy.server();
    let port = proxy.port();
    let endpoint = if server.contains(':') {
        format!("[{server}]:{port}")
    } else {
        format!("{server}:{port}")
    };
    let security = match proxy.security_label() {
        "tls" => SourceNodeSecurity::Tls,
        "reality" => SourceNodeSecurity::Reality,
        "none" => SourceNodeSecurity::None,
        _ => SourceNodeSecurity::Unspecified,
    };
    let transport = match proxy.transport_label() {
        "ws" => Some("WebSocket"),
        "grpc" => Some("gRPC"),
        "tcp" => Some("TCP"),
        "h2" => Some("HTTP/2"),
        _ => None,
    };
    SourceNodePreview {
        name: proxy.name().as_str().to_owned(),
        protocol: "VLESS",
        endpoint,
        detail: SourceNodeDetail::Vless {
            security,
            transport,
        },
    }
}

fn parse_generic_single_node(input: &str) -> Result<SourceNodePreview, SubscriptionInputError> {
    if input.trim() != input
        || input.chars().any(char::is_control)
        || input.len() > MAX_SUBSCRIPTION_BYTES
    {
        return Err(SubscriptionInputError::InvalidSingleNode);
    }
    let (scheme, remainder) = input
        .split_once("://")
        .ok_or(SubscriptionInputError::InvalidSingleNode)?;
    if remainder.is_empty() || remainder.chars().any(char::is_whitespace) {
        return Err(SubscriptionInputError::InvalidSingleNode);
    }
    let protocol = match scheme {
        "vmess" => "VMess",
        "ss" => "Shadowsocks",
        "ssr" => "ShadowsocksR",
        "trojan" => "Trojan",
        "hysteria" => "Hysteria",
        "hysteria2" | "hy2" => "Hysteria2",
        "tuic" => "TUIC",
        "wireguard" => "WireGuard",
        _ if scheme.eq_ignore_ascii_case("http") || scheme.eq_ignore_ascii_case("https") => {
            return Err(SubscriptionInputError::InvalidSingleNode);
        }
        _ => "Single node",
    };
    let (without_fragment, fragment) = remainder
        .split_once('#')
        .map_or((remainder, None), |(value, fragment)| {
            (value, Some(fragment))
        });
    let name = fragment
        .and_then(percent_decode)
        .filter(|name| !name.trim().is_empty())
        .unwrap_or_else(|| format!("{protocol} node"));
    let endpoint = without_fragment
        .split('?')
        .next()
        .and_then(|value| value.rsplit('@').next())
        .filter(|value| value.contains(':') && value.len() <= 128)
        .unwrap_or("Single node")
        .to_owned();
    Ok(SourceNodePreview {
        name,
        protocol,
        endpoint,
        detail: SourceNodeDetail::SingleNode,
    })
}

fn percent_decode(value: &str) -> Option<String> {
    percent_encoding::percent_decode_str(value)
        .decode_utf8()
        .ok()
        .map(std::borrow::Cow::into_owned)
}

fn append_default_reality_mlkem768(uri: &str) -> String {
    let (base, fragment) = uri
        .split_once('#')
        .map_or((uri, None), |(left, right)| (left, Some(right)));
    let updated_base = if let Some((authority, query)) = base.split_once('?') {
        let mut replaced = false;
        let mut parts: Vec<String> = query
            .split('&')
            .filter(|part| !part.is_empty())
            .map(|part| {
                if let Some((key, _)) = part.split_once('=')
                    && key.eq_ignore_ascii_case("support-x25519mlkem768")
                {
                    replaced = true;
                    "support-x25519mlkem768=true".to_owned()
                } else {
                    part.to_owned()
                }
            })
            .collect();
        if !replaced {
            parts.push("support-x25519mlkem768=true".to_owned());
        }
        format!("{authority}?{}", parts.join("&"))
    } else {
        format!("{base}?support-x25519mlkem768=true")
    };
    match fragment {
        Some(frag) => format!("{updated_base}#{frag}"),
        None => updated_base,
    }
}

#[cfg(test)]
mod tests {
    use super::{
        SingleNodeSource, SourceKind, SourceNodeDetail, SourceNodeSecurity, SubscriptionInputError,
        validate_single_node_preview, validate_subscription_preview,
    };

    #[test]
    fn recognizes_http_and_https_subscription_sources() {
        let preview = validate_subscription_preview(
            "https://subscription.example.invalid/client?token=fixture-secret",
        )
        .expect("fixture HTTPS subscription should validate");

        assert_eq!(preview.kind, SourceKind::HttpsSubscription);
        assert!(preview.nodes.is_empty());

        let http = validate_subscription_preview(
            "http://subscription.example.invalid/client?token=fixture-secret",
        )
        .expect("Mihomo accepts HTTP proxy providers");
        assert_eq!(http.kind, SourceKind::HttpSubscription);
        assert!(http.nodes.is_empty());
    }

    #[test]
    fn recognizes_vless_share_link_as_a_real_single_node_preview() {
        let preview = validate_single_node_preview(
            "vless://00000000-0000-4000-8000-000000000000@edge.example.invalid:443?security=tls&type=ws#Tokyo%20Edge",
        )
        .expect("valid VLESS share link should be recognized");

        assert_eq!(preview.kind, SourceKind::SingleNode);
        assert_eq!(preview.nodes.len(), 1);
        assert_eq!(preview.nodes[0].name, "Tokyo Edge");
        assert_eq!(preview.nodes[0].protocol, "VLESS");
        assert_eq!(preview.nodes[0].endpoint, "edge.example.invalid:443");
        assert_eq!(
            preview.nodes[0].detail,
            SourceNodeDetail::Vless {
                security: SourceNodeSecurity::Tls,
                transport: Some("WebSocket"),
            }
        );
        assert!(!format!("{preview:?}").contains("00000000"));
    }

    #[test]
    fn recognizes_reality_tcp_with_an_empty_optional_header_type() {
        let preview = validate_single_node_preview(
            "vless://00000000-0000-4000-8000-000000000000@198.51.100.7:443?security=reality&encryption=none&pbk=fixture_reality-public-key&headerType=&fp=chrome&type=tcp&flow=xtls-rprx-vision&sni=cdn.example.invalid#Reality%20TCP",
        )
        .expect("QX-style empty optional query fields should be accepted");

        assert_eq!(preview.kind, SourceKind::SingleNode);
        assert_eq!(preview.nodes[0].name, "Reality TCP");
        assert_eq!(
            preview.nodes[0].detail,
            SourceNodeDetail::Vless {
                security: SourceNodeSecurity::Reality,
                transport: Some("TCP"),
            }
        );
    }

    #[test]
    fn vless_source_keeps_credentials_out_of_debug_output() {
        let source = SingleNodeSource::parse(
            "vless://00000000-0000-4000-8000-000000000000@edge.example.invalid:443?security=tls#Saved",
        )
        .expect("fixture VLESS link should parse");

        assert_eq!(source.preview().name, "Saved");
        assert_eq!(format!("{source:?}"), "SingleNodeSource(<redacted>)");
        assert!(!format!("{source:?}").contains("00000000"));
    }

    #[test]
    fn vless_source_name_field_replaces_the_share_link_fragment() {
        let input = "vless://00000000-0000-4000-8000-000000000000@edge.example.invalid:443?security=tls#Old";
        let renamed = SingleNodeSource::input_with_name(input, "香港 节点").expect("renamed VLESS");
        let source = SingleNodeSource::parse(&renamed).expect("renamed source should parse");

        assert_eq!(source.preview().name, "香港 节点");
        assert!(renamed.ends_with("#%E9%A6%99%E6%B8%AF%20%E8%8A%82%E7%82%B9"));
    }

    #[test]
    fn invalid_source_error_never_contains_the_input() {
        let input = "ftp://subscription.example.invalid/private-token";
        let error = validate_subscription_preview(input).expect_err("FTP must be rejected");

        assert_eq!(error, SubscriptionInputError::UnsupportedSource);
        assert!(!format!("{error:?}").contains(input));
        assert!(!error.to_string().contains("private-token"));
    }

    #[test]
    fn generic_single_node_failures_are_not_reported_as_vless_parse_errors() {
        assert_eq!(
            validate_single_node_preview("https://subscription.example.invalid/profile"),
            Err(SubscriptionInputError::InvalidSingleNode)
        );
        assert_eq!(
            validate_single_node_preview("ss://with whitespace"),
            Err(SubscriptionInputError::InvalidSingleNode)
        );
    }

    #[test]
    fn reality_single_node_preserves_explicit_mlkem768_and_defaults_runtime_provider_to_true() {
        let base_reality = "vless://00000000-0000-4000-8000-000000000000@198.51.100.7:443?encryption=none&security=reality&pbk=fixture-key&fp=chrome&type=tcp&flow=xtls-rprx-vision&sni=cdn.example.invalid#Old";
        let stored_named =
            SingleNodeSource::input_with_name(base_reality, "东京GCP").expect("input_with_name");
        assert!(!stored_named.contains("support-x25519mlkem768"));
        assert!(stored_named.ends_with("#%E4%B8%9C%E4%BA%ACGCP"));

        let runtime_default =
            SingleNodeSource::mihomo_runtime_input_with_name(base_reality, "东京GCP")
                .expect("runtime default mlkem768");
        assert!(runtime_default.contains("&support-x25519mlkem768=true#"));
        assert_eq!(
            SingleNodeSource::parse(&runtime_default)
                .expect("runtime link parses")
                .preview()
                .name,
            "东京GCP"
        );

        let explicit_true = "vless://00000000-0000-4000-8000-000000000000@198.51.100.7:443?encryption=none&security=reality&pbk=fixture-key&fp=chrome&type=tcp&support-x25519mlkem768=true#Old";
        let runtime_true =
            SingleNodeSource::mihomo_runtime_input_with_name(explicit_true, "东京GCP")
                .expect("explicit true");
        assert_eq!(runtime_true.matches("support-x25519mlkem768").count(), 1);
        assert!(runtime_true.contains("support-x25519mlkem768=true"));
        assert!(runtime_true.ends_with("#%E4%B8%9C%E4%BA%ACGCP"));

        let explicit_false = "vless://00000000-0000-4000-8000-000000000000@198.51.100.7:443?encryption=none&security=reality&pbk=fixture-key&fp=chrome&type=tcp&support-x25519mlkem768=false#Old";
        let runtime_false =
            SingleNodeSource::mihomo_runtime_input_with_name(explicit_false, "Legacy")
                .expect("explicit false");
        assert_eq!(runtime_false.matches("support-x25519mlkem768").count(), 1);
        assert!(runtime_false.contains("support-x25519mlkem768=false"));
        assert!(runtime_false.ends_with("#Legacy"));

        let empty_param = "vless://00000000-0000-4000-8000-000000000000@198.51.100.7:443?encryption=none&security=reality&pbk=fixture-key&support-x25519mlkem768=#Old";
        let runtime_empty = SingleNodeSource::mihomo_runtime_input_with_name(empty_param, "Empty")
            .expect("empty mlkem param");
        assert_eq!(runtime_empty.matches("support-x25519mlkem768").count(), 1);
        assert!(runtime_empty.contains("support-x25519mlkem768=true#Empty"));
    }
}
