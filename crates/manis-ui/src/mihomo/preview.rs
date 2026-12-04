use super::*;
use std::net::TcpListener;

pub(super) struct PreviewWorkspace {
    dir: tempfile::TempDir,
}

impl PreviewWorkspace {
    pub(super) fn create() -> Result<Self, std::io::Error> {
        #[cfg(unix)]
        let temp_root = Path::new("/tmp");
        #[cfg(not(unix))]
        let temp_root = env::temp_dir();
        let mut builder = tempfile::Builder::new();
        builder.prefix("manis-p-");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            builder.permissions(std::fs::Permissions::from_mode(0o700));
        }
        let dir = builder.tempdir_in(temp_root)?;
        Ok(Self { dir })
    }

    pub(super) fn path(&self) -> &Path {
        self.dir.path()
    }
}

pub(crate) fn discover_subscription_proxy_nameservers(source: &SecretUrl) -> Vec<ProxyDnsServer> {
    if let Ok(document) = download_subscription_document(source) {
        let nameservers = extract_subscription_proxy_nameservers(&document);
        record_event(
            LogLevel::Info,
            "subscription.metadata.loaded",
            format!("proxy_dns_count={}", nameservers.len()),
        );
        nameservers
    } else {
        record_event(
            LogLevel::Warn,
            "subscription.metadata.unavailable",
            "proxy_dns_count=0; using safe defaults",
        );
        Vec::new()
    }
}

fn download_subscription_document(source: &SecretUrl) -> Result<String, ()> {
    let config = Agent::config_builder()
        .https_only(source.is_https())
        .max_redirects(SUBSCRIPTION_MAX_REDIRECTS)
        .timeout_global(Some(SUBSCRIPTION_DOWNLOAD_TIMEOUT))
        .user_agent("clash.meta")
        .build();
    let agent: Agent = config.into();
    let mut response = source
        .expose_to(|url| agent.get(url).call())
        .map_err(|_error| ())?;
    if source.is_https() && response.get_uri().scheme_str() != Some("https") {
        return Err(());
    }
    let document = response
        .body_mut()
        .with_config()
        .limit(MAX_SUBSCRIPTION_DOCUMENT_BYTES + 1)
        .lossy_utf8(false)
        .read_to_string()
        .map_err(|_error| ())?;
    if document.len() as u64 > MAX_SUBSCRIPTION_DOCUMENT_BYTES {
        return Err(());
    }
    Ok(document)
}

#[derive(serde::Deserialize)]
struct SubscriptionDnsDocument {
    #[serde(default)]
    dns: Option<SubscriptionDnsSection>,
}

#[derive(serde::Deserialize)]
struct SubscriptionDnsSection {
    #[serde(rename = "proxy-server-nameserver", default)]
    proxy_server_nameserver: Vec<String>,
}

pub(super) fn extract_subscription_proxy_nameservers(document: &str) -> Vec<ProxyDnsServer> {
    let Ok(parsed) = serde_saphyr::from_str::<SubscriptionDnsDocument>(document) else {
        return Vec::new();
    };
    let Some(dns) = parsed.dns else {
        return Vec::new();
    };
    let mut nameservers = Vec::new();
    for raw in dns.proxy_server_nameserver {
        if let Ok(nameserver) = ProxyDnsServer::parse_https(raw.trim())
            && !nameservers.contains(&nameserver)
        {
            nameservers.push(nameserver);
            if nameservers.len() == MAX_SUBSCRIPTION_PROXY_DNS_SERVERS {
                break;
            }
        }
    }
    nameservers
}

pub(crate) fn preview_subscription(
    input: &str,
) -> Result<Vec<LoadedProvider>, SubscriptionPreviewError> {
    let binary = discover_preview_binary()?;
    preview_subscription_with_binary(input, &binary)
}

pub(crate) fn preview_single_node(
    input: &str,
) -> Result<Vec<LoadedProvider>, SubscriptionStoreError> {
    #[cfg(not(any(unix, windows)))]
    {
        let _ = input;
        return Err(SubscriptionStoreError::StoreUnavailable);
    }
    #[cfg(any(unix, windows))]
    {
        let binary =
            discover_preview_binary().map_err(|_error| SubscriptionStoreError::StoreUnavailable)?;
        for attempt in 0..PREVIEW_ENGINE_START_ATTEMPTS {
            let workspace = PreviewWorkspace::create()
                .map_err(|_error| SubscriptionStoreError::StoreUnavailable)?;
            write_private_atomic(workspace.path(), "single-node.txt", input.as_bytes())
                .map_err(|_error| SubscriptionStoreError::StoreUnavailable)?;
            let mixed_port = reserve_preview_port()
                .map_err(|_error| SubscriptionStoreError::StoreUnavailable)?;
            let profile = Profile::qx_sources_with_groups_and_local_providers(
                Vec::new(),
                vec!["./single-node.txt".to_owned()],
                Vec::new(),
                Vec::new(),
                mixed_port,
            )
            .map_err(|_error| SubscriptionStoreError::InvalidSource)?;
            let yaml = render_mihomo_yaml(&profile)
                .map_err(|_error| SubscriptionStoreError::InvalidSource)?;
            let config_file =
                write_private_atomic(workspace.path(), "preview.yaml", yaml.as_bytes())
                    .map_err(|_error| SubscriptionStoreError::StoreUnavailable)?;
            let controller = default_managed_endpoint(workspace.path());
            let config = ManagedEngineConfig::new(
                binary.clone(),
                config_file,
                workspace.path().to_owned(),
                controller,
            );
            let mut manager = EngineManager::new(
                config,
                ReadinessPolicy::default(),
                Box::new(MihomoReadinessProbe),
            );
            let endpoint = match manager.start() {
                Ok(endpoint) => endpoint,
                Err(_) if attempt + 1 < PREVIEW_ENGINE_START_ATTEMPTS => continue,
                Err(_) => return Err(SubscriptionStoreError::InvalidSource),
            };
            let providers = wait_for_preview_providers(&endpoint, "Single node 1")
                .map_err(|_error| SubscriptionStoreError::InvalidSource);
            manager
                .stop()
                .map_err(|_error| SubscriptionStoreError::StoreUnavailable)?;
            return providers;
        }
        Err(SubscriptionStoreError::InvalidSource)
    }
}

pub(crate) fn preview_imported_subscription(
    subscription: &SecretUrl,
) -> Result<Vec<LoadedProvider>, SubscriptionPreviewError> {
    let binary = discover_preview_binary()?;
    preview_secret_subscription_with_binary(subscription, &binary)
}

pub(super) fn preview_subscription_with_binary(
    input: &str,
    binary: &Path,
) -> Result<Vec<LoadedProvider>, SubscriptionPreviewError> {
    let subscription = SecretUrl::parse_subscription(input)
        .map_err(|_error| SubscriptionPreviewError::InvalidSource)?;
    preview_secret_subscription_with_binary(&subscription, binary)
}

pub(super) fn preview_secret_subscription_with_binary(
    subscription: &SecretUrl,
    binary: &Path,
) -> Result<Vec<LoadedProvider>, SubscriptionPreviewError> {
    #[cfg(not(any(unix, windows)))]
    {
        let _ = (subscription, binary);
        return Err(SubscriptionPreviewError::UnsupportedPlatform);
    }

    #[cfg(any(unix, windows))]
    {
        let binary = canonical_binary(binary)?;
        for attempt in 0..PREVIEW_ENGINE_START_ATTEMPTS {
            let workspace = PreviewWorkspace::create()
                .map_err(|_error| SubscriptionPreviewError::WorkspaceUnavailable)?;
            let mixed_port = reserve_preview_port()?;
            let profile = Profile::subscription_preview(subscription.clone(), mixed_port)
                .map_err(|_error| SubscriptionPreviewError::ProfileUnavailable)?;
            let yaml = render_mihomo_yaml(&profile)
                .map_err(|_error| SubscriptionPreviewError::ProfileUnavailable)?;
            let config_file =
                write_private_atomic(workspace.path(), "preview.yaml", yaml.as_bytes())
                    .map_err(|_error| SubscriptionPreviewError::WorkspaceUnavailable)?;
            let controller = default_managed_endpoint(workspace.path());
            let config = ManagedEngineConfig::new(
                binary.clone(),
                config_file,
                workspace.path().to_owned(),
                controller,
            );
            let mut manager = EngineManager::new(
                config,
                ReadinessPolicy::default(),
                Box::new(MihomoReadinessProbe),
            );
            let endpoint = match manager.start() {
                Ok(endpoint) => endpoint,
                Err(_) if attempt + 1 < PREVIEW_ENGINE_START_ATTEMPTS => continue,
                Err(_) => return Err(SubscriptionPreviewError::EngineUnavailable),
            };
            let providers = wait_for_preview_providers(&endpoint, "subscription");
            manager
                .stop()
                .map_err(|_error| SubscriptionPreviewError::EngineUnavailable)?;
            return providers;
        }
        Err(SubscriptionPreviewError::EngineUnavailable)
    }
}

fn discover_preview_binary() -> Result<PathBuf, SubscriptionPreviewError> {
    #[cfg(debug_assertions)]
    if let Some(explicit) = brand::env_var_os(BINARY_ENV, LEGACY_RELAY_BINARY_ENV) {
        return canonical_binary(Path::new(&explicit));
    }
    core_update::managed_core_binary_path()
        .map_err(|_error| SubscriptionPreviewError::BinaryUnavailable)
        .and_then(|path| canonical_binary(&path))
}

pub(super) fn canonical_binary(path: &Path) -> Result<PathBuf, SubscriptionPreviewError> {
    let canonical = path
        .canonicalize()
        .map_err(|_error| SubscriptionPreviewError::BinaryUnavailable)?;
    canonical
        .is_file()
        .then_some(canonical)
        .ok_or(SubscriptionPreviewError::BinaryUnavailable)
}

fn reserve_preview_port() -> Result<u16, SubscriptionPreviewError> {
    TcpListener::bind("127.0.0.1:0")
        .and_then(|listener| listener.local_addr())
        .map(|address| address.port())
        .map_err(|_error| SubscriptionPreviewError::WorkspaceUnavailable)
}

#[cfg(any(unix, windows))]
fn wait_for_preview_providers(
    endpoint: &ControllerEndpoint,
    expected_name: &str,
) -> Result<Vec<LoadedProvider>, SubscriptionPreviewError> {
    let client = controller_client(&endpoint.uri(), None, |config| config)
        .map_err(|_error| SubscriptionPreviewError::UnsupportedPlatform)?;
    for attempt in 0..PREVIEW_PROVIDER_ATTEMPTS {
        if let Ok(providers) = client.fetch_proxy_providers() {
            let providers = load_preview_provider(&providers, expected_name);
            if providers.iter().any(|provider| !provider.nodes.is_empty()) {
                return Ok(providers);
            }
        }
        if attempt + 1 < PREVIEW_PROVIDER_ATTEMPTS {
            thread::sleep(PREVIEW_PROVIDER_DELAY);
        }
    }
    match client.fetch_proxy_providers() {
        Ok(providers)
            if providers
                .iter()
                .any(|provider| provider.name == expected_name && !provider.proxies.is_empty()) =>
        {
            Ok(load_preview_provider(&providers, expected_name))
        }
        Ok(_) => Err(SubscriptionPreviewError::EmptyProvider),
        Err(_) => Err(SubscriptionPreviewError::ProviderUnavailable),
    }
}
