#[cfg(test)]
use std::io::Read;

use crate::update_common::{self, DownloadProgress, HttpDownloadError};

use super::{CoreUpdateError, CoreUpdateFailureKind, DOWNLOAD_TIMEOUT};

const CORE_UPDATER_USER_AGENT: &str = "Manis/0.1 Mihomo-Core-Updater";

pub(super) fn download_text(url: &str, max_bytes: u64) -> Result<String, CoreUpdateError> {
    let bytes = download_bytes(url, max_bytes)?;
    String::from_utf8(bytes).map_err(|error| {
        CoreUpdateError::caused(
            CoreUpdateFailureKind::InvalidReleaseMetadata,
            "decode release metadata",
            error,
        )
    })
}

pub(super) fn download_bytes(url: &str, max_bytes: u64) -> Result<Vec<u8>, CoreUpdateError> {
    update_common::download_bytes(url, max_bytes, DOWNLOAD_TIMEOUT, CORE_UPDATER_USER_AGENT)
        .map_err(|error| map_http_error(error, "request core update"))
}

pub(super) fn download_bytes_with_progress(
    url: &str,
    fallback_total_bytes: Option<u64>,
    max_bytes: u64,
    on_progress: impl FnMut(DownloadProgress),
) -> Result<Vec<u8>, CoreUpdateError> {
    update_common::download_bytes_with_progress(
        url,
        fallback_total_bytes,
        max_bytes,
        DOWNLOAD_TIMEOUT,
        CORE_UPDATER_USER_AGENT,
        on_progress,
    )
    .map_err(|error| map_http_error(error, "read core update stream"))
}

#[cfg(test)]
pub(super) fn read_bytes_stream(
    reader: &mut impl Read,
    total_bytes: Option<u64>,
    max_bytes: u64,
    on_progress: impl FnMut(DownloadProgress),
) -> Result<Vec<u8>, CoreUpdateError> {
    update_common::read_bytes_stream(reader, total_bytes, max_bytes, on_progress)
        .map_err(|error| map_http_error(error, "read core update stream"))
}

#[cfg(test)]
pub(super) fn enforce_body_limit(
    bytes: Vec<u8>,
    max_bytes: u64,
) -> Result<Vec<u8>, CoreUpdateError> {
    update_common::enforce_body_limit(bytes, max_bytes)
        .map_err(|error| map_http_error(error, "read core update response"))
}

fn map_http_error(error: HttpDownloadError, operation: &'static str) -> CoreUpdateError {
    match error {
        HttpDownloadError::InsecureRedirect => CoreUpdateError::InsecureRedirect,
        HttpDownloadError::BodyTooLarge => CoreUpdateError::PackageTooLarge,
        HttpDownloadError::Transport(source) => {
            CoreUpdateError::caused(CoreUpdateFailureKind::NetworkUnavailable, operation, source)
        }
        HttpDownloadError::Read(source) => {
            CoreUpdateError::caused(CoreUpdateFailureKind::NetworkUnavailable, operation, source)
        }
    }
}
