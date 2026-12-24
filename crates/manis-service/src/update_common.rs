use std::io::Read;
use std::time::{Duration, Instant};

use serde::Deserialize;
use sha2::{Digest as _, Sha256};
use ureq::{Agent, ResponseExt as _};

const MAX_REDIRECTS: u32 = 5;
const DOWNLOAD_CHUNK_BYTES: usize = 32 * 1024;
const PROGRESS_EMIT_INTERVAL: Duration = Duration::from_millis(100);

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct DownloadProgress {
    pub downloaded_bytes: u64,
    pub total_bytes: Option<u64>,
    pub bytes_per_second: u64,
}

impl DownloadProgress {
    #[must_use]
    pub fn percent(self) -> Option<u8> {
        let total = self.total_bytes.filter(|total| *total > 0)?;
        let scaled = u128::from(self.downloaded_bytes.min(total)) * 100 / u128::from(total);
        u8::try_from(scaled).ok()
    }
}

#[derive(Debug, Deserialize)]
pub struct GithubRelease {
    pub tag_name: String,
    #[serde(default)]
    pub target_commitish: String,
    #[serde(default)]
    pub draft: bool,
    pub prerelease: bool,
    pub assets: Vec<GithubAsset>,
}

#[derive(Debug, Deserialize)]
pub struct GithubAsset {
    pub name: String,
    pub browser_download_url: String,
    pub digest: Option<String>,
    #[serde(default)]
    pub size: Option<u64>,
}

#[derive(Debug)]
pub enum HttpDownloadError {
    InsecureRedirect,
    BodyTooLarge,
    Transport(ureq::Error),
    Read(std::io::Error),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum DigestError {
    Invalid,
    Mismatch,
}

#[must_use]
pub fn https_agent(timeout: Duration, user_agent: &str) -> Agent {
    Agent::config_builder()
        .https_only(true)
        .max_redirects(MAX_REDIRECTS)
        .timeout_global(Some(timeout))
        .user_agent(user_agent)
        .build()
        .into()
}

/// # Errors
///
/// Returns an error if validation, runtime I/O, or persistence fails.
pub fn download_bytes(
    url: &str,
    max_bytes: u64,
    timeout: Duration,
    user_agent: &str,
) -> Result<Vec<u8>, HttpDownloadError> {
    let agent = https_agent(timeout, user_agent);
    let mut response = agent.get(url).call().map_err(map_request_error)?;
    require_https(&response)?;
    response
        .body_mut()
        .with_config()
        .limit(max_bytes + 1)
        .read_to_vec()
        .map_err(map_body_error)
        .and_then(|bytes| enforce_body_limit(bytes, max_bytes))
}

/// # Errors
///
/// Returns an error if validation, runtime I/O, or persistence fails.
pub fn download_bytes_with_progress(
    url: &str,
    fallback_total_bytes: Option<u64>,
    max_bytes: u64,
    timeout: Duration,
    user_agent: &str,
    on_progress: impl FnMut(DownloadProgress),
) -> Result<Vec<u8>, HttpDownloadError> {
    let agent = https_agent(timeout, user_agent);
    let mut response = agent.get(url).call().map_err(map_request_error)?;
    require_https(&response)?;
    let header_total_bytes = response
        .headers()
        .get("content-length")
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.trim().parse::<u64>().ok())
        .filter(|total| *total > 0);
    let total_bytes =
        header_total_bytes.or_else(|| fallback_total_bytes.filter(|total| *total > 0));
    let mut reader = response.body_mut().as_reader();
    read_bytes_stream(&mut reader, total_bytes, max_bytes, on_progress)
}

/// # Errors
///
/// Returns an error if validation, runtime I/O, or persistence fails.
pub fn read_bytes_stream(
    reader: &mut impl Read,
    total_bytes: Option<u64>,
    max_bytes: u64,
    mut on_progress: impl FnMut(DownloadProgress),
) -> Result<Vec<u8>, HttpDownloadError> {
    if total_bytes.is_some_and(|total| total > max_bytes) {
        return Err(HttpDownloadError::BodyTooLarge);
    }
    let initial_capacity = total_bytes
        .and_then(|total| usize::try_from(total.min(max_bytes)).ok())
        .unwrap_or(0);
    let mut bytes = Vec::with_capacity(initial_capacity);
    let mut buffer = vec![0_u8; DOWNLOAD_CHUNK_BYTES];
    let started_at = Instant::now();
    let mut last_emit = started_at;
    let mut last_sample_at = started_at;
    let mut last_sample_bytes = 0_u64;
    let mut smoothed_speed = 0_u64;

    on_progress(DownloadProgress {
        downloaded_bytes: 0,
        total_bytes,
        bytes_per_second: 0,
    });

    loop {
        let read = reader.read(&mut buffer).map_err(HttpDownloadError::Read)?;
        if read == 0 {
            break;
        }
        let next_len = bytes
            .len()
            .checked_add(read)
            .ok_or(HttpDownloadError::BodyTooLarge)?;
        if next_len as u64 > max_bytes {
            return Err(HttpDownloadError::BodyTooLarge);
        }
        bytes.extend_from_slice(&buffer[..read]);
        let downloaded = bytes.len() as u64;
        let now = Instant::now();
        if now.duration_since(last_emit) >= PROGRESS_EMIT_INTERVAL {
            smoothed_speed = compute_transfer_speed(
                downloaded,
                last_sample_bytes,
                now.duration_since(last_sample_at),
                now.duration_since(started_at),
                smoothed_speed,
            );
            last_sample_bytes = downloaded;
            last_sample_at = now;
            last_emit = now;
            on_progress(DownloadProgress {
                downloaded_bytes: downloaded,
                total_bytes,
                bytes_per_second: smoothed_speed,
            });
        }
    }

    let downloaded = bytes.len() as u64;
    let now = Instant::now();
    let final_speed = compute_transfer_speed(
        downloaded,
        last_sample_bytes,
        now.duration_since(last_sample_at),
        now.duration_since(started_at),
        smoothed_speed,
    );
    on_progress(DownloadProgress {
        downloaded_bytes: downloaded,
        total_bytes: total_bytes.or(Some(downloaded)),
        bytes_per_second: final_speed,
    });
    Ok(bytes)
}

/// # Errors
///
/// Returns an error if validation, runtime I/O, or persistence fails.
pub fn enforce_body_limit(bytes: Vec<u8>, max_bytes: u64) -> Result<Vec<u8>, HttpDownloadError> {
    if bytes.len() as u64 > max_bytes {
        Err(HttpDownloadError::BodyTooLarge)
    } else {
        Ok(bytes)
    }
}

#[must_use]
pub fn parse_sha256_digest(value: &str) -> Option<String> {
    let digest = value.trim().strip_prefix("sha256:")?;
    is_sha256_hex(digest).then(|| digest.to_ascii_lowercase())
}

#[must_use]
pub fn is_sha256_hex(value: &str) -> bool {
    value.len() == 64 && value.bytes().all(|byte| byte.is_ascii_hexdigit())
}

/// # Errors
///
/// Returns an error if validation, runtime I/O, or persistence fails.
pub fn verify_sha256_digest(bytes: &[u8], expected: &str) -> Result<(), DigestError> {
    if !is_sha256_hex(expected) {
        return Err(DigestError::Invalid);
    }
    let actual = hex::encode(Sha256::digest(bytes));
    if actual.eq_ignore_ascii_case(expected) {
        Ok(())
    } else {
        Err(DigestError::Mismatch)
    }
}

fn require_https(response: &ureq::http::Response<ureq::Body>) -> Result<(), HttpDownloadError> {
    if response.get_uri().scheme_str() == Some("https") {
        Ok(())
    } else {
        Err(HttpDownloadError::InsecureRedirect)
    }
}

fn map_request_error(error: ureq::Error) -> HttpDownloadError {
    if matches!(&error, ureq::Error::RequireHttpsOnly(_)) {
        HttpDownloadError::InsecureRedirect
    } else {
        HttpDownloadError::Transport(error)
    }
}

fn map_body_error(error: ureq::Error) -> HttpDownloadError {
    if matches!(&error, ureq::Error::BodyExceedsLimit(_)) {
        HttpDownloadError::BodyTooLarge
    } else {
        HttpDownloadError::Transport(error)
    }
}

fn compute_transfer_speed(
    downloaded_bytes: u64,
    last_sample_bytes: u64,
    window_elapsed: Duration,
    total_elapsed: Duration,
    previous_speed: u64,
) -> u64 {
    let delta = downloaded_bytes.saturating_sub(last_sample_bytes);
    let instant_speed = rate_bytes_per_second(delta, window_elapsed)
        .or_else(|| rate_bytes_per_second(downloaded_bytes, total_elapsed))
        .unwrap_or(previous_speed);
    if previous_speed == 0 {
        instant_speed
    } else {
        (previous_speed * 2 + instant_speed) / 3
    }
}

fn rate_bytes_per_second(bytes: u64, elapsed: Duration) -> Option<u64> {
    let millis = elapsed.as_millis();
    if bytes == 0 || millis == 0 {
        return None;
    }
    let scaled = u128::from(bytes) * 1_000 / millis;
    u64::try_from(scaled).ok()
}
