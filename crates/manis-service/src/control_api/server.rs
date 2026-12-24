#[derive(Debug, thiserror::Error)]
#[cfg_attr(not(unix), allow(dead_code))]
pub enum TransportError {
    #[error("Manis daemon is not running: {0}")]
    DaemonNotRunning(String),
    #[error("control socket request timed out: {0}")]
    Timeout(String),
    #[error("control socket security check failed: {0}")]
    SecurityViolation(String),
    #[error("control socket response exceeded maximum size")]
    ResponseTooLarge,
    #[error("control socket protocol error: {0}")]
    Protocol(String),
    #[error("control socket I/O error: {0}")]
    Io(String),
}

impl TransportError {
    /// Stable machine-readable error code for this transport failure.
    #[must_use]
    pub const fn code(&self) -> &'static str {
        match self {
            Self::DaemonNotRunning(_) => "daemon_not_running",
            Self::Timeout(_) => "daemon_timeout",
            Self::SecurityViolation(_) => "control_socket_unsafe",
            Self::ResponseTooLarge => "response_too_large",
            Self::Protocol(_) => "protocol_error",
            Self::Io(_) => "transport_io_error",
        }
    }
}

#[cfg(unix)]
mod unix_impl {
    use std::fs;
    use std::io::{BufRead as _, BufReader, Read as _, Write as _};
    use std::os::unix::fs::{FileTypeExt as _, PermissionsExt as _};
    use std::os::unix::net::UnixStream;
    use std::path::{Path, PathBuf};
    use std::sync::Arc;
    use std::time::Duration;

    use smol::io::{
        AsyncBufReadExt as _, AsyncReadExt as _, AsyncWriteExt as _, BufReader as AsyncBufReader,
    };
    use smol::net::unix::{UnixListener as AsyncUnixListener, UnixStream as AsyncUnixStream};

    use crate::diagnostics::{LogLevel, record_event};

    use super::super::protocol::{ControlRequest, ControlResponse, ResponseSource};

    pub(super) const CONTROL_SOCKET_NAME: &str = "control.sock";
    const MAX_REQUEST_BYTES: u64 = 1024 * 1024;
    const MAX_CONCURRENT_CONNECTIONS: usize = 16;
    const CONTROL_QUEUE_CAPACITY: usize = 64;
    const SOCKET_IO_TIMEOUT: Duration = Duration::from_secs(5);

    type PendingControlCall = (ControlRequest, async_channel::Sender<ControlResponse>);

    /// Guard that keeps the local Unix-domain Control API server alive until dropped.
    pub struct ControlServerHandle {
        socket_path: PathBuf,
        shutdown_tx: async_channel::Sender<()>,
    }

    impl ControlServerHandle {
        /// Path to the bound control socket.
        #[must_use]
        pub fn socket_path(&self) -> &Path {
            &self.socket_path
        }
    }

    impl Drop for ControlServerHandle {
        fn drop(&mut self) {
            self.shutdown_tx.close();
            let _ = fs::remove_file(&self.socket_path);
        }
    }

    pub fn socket_path_in(directory: &Path) -> PathBuf {
        directory.join(CONTROL_SOCKET_NAME)
    }

    /// Starts a UI-framework-agnostic local Unix-domain Control API server in `directory`.
    ///
    /// Returns `None` if the socket path fails safety checks or cannot be bound.
    #[must_use]
    pub fn start_server<F>(directory: &Path, handler: F) -> Option<ControlServerHandle>
    where
        F: Fn(ControlRequest) -> ControlResponse + Send + Sync + 'static,
    {
        let socket_path = prepare_socket_path(directory)?;
        let listener = match AsyncUnixListener::bind(&socket_path) {
            Ok(listener) => listener,
            Err(error) => {
                record_event(LogLevel::Warn, "control_api.bind_failed", error.to_string());
                return None;
            }
        };
        if let Err(error) = fs::set_permissions(&socket_path, fs::Permissions::from_mode(0o600)) {
            record_event(
                LogLevel::Warn,
                "control_api.permissions_failed",
                error.to_string(),
            );
            let _ = fs::remove_file(&socket_path);
            return None;
        }

        let (tx, rx) = async_channel::bounded::<PendingControlCall>(CONTROL_QUEUE_CAPACITY);
        let (shutdown_tx, shutdown_rx) = async_channel::bounded::<()>(1);
        let handler = Arc::new(handler);

        let accept_shutdown = shutdown_rx.clone();
        let tx_for_accept = tx;
        let accept_spawn = std::thread::Builder::new()
            .name("manis-control-accept".to_owned())
            .spawn(move || {
                smol::block_on(async move {
                    let permits =
                        Arc::new(async_channel::bounded::<()>(MAX_CONCURRENT_CONNECTIONS));
                    loop {
                        enum AcceptEvent {
                            Conn(std::io::Result<AsyncUnixStream>),
                            Shutdown,
                        }
                        let event = smol::future::or(
                            async {
                                AcceptEvent::Conn(listener.accept().await.map(|(stream, _)| stream))
                            },
                            async {
                                let _ = accept_shutdown.recv().await;
                                AcceptEvent::Shutdown
                            },
                        )
                        .await;
                        let stream = match event {
                            AcceptEvent::Shutdown => break,
                            AcceptEvent::Conn(Ok(stream)) => stream,
                            AcceptEvent::Conn(Err(_)) => continue,
                        };
                        if permits.0.send(()).await.is_err() {
                            break;
                        }
                        let tx = tx_for_accept.clone();
                        let release = permits.1.clone();
                        smol::spawn(async move {
                            handle_connection(stream, &tx).await;
                            let _ = release.try_recv();
                        })
                        .detach();
                    }
                });
            });

        if let Err(error) = accept_spawn {
            record_event(
                LogLevel::Warn,
                "control_api.accept_thread_failed",
                error.to_string(),
            );
            let _ = fs::remove_file(&socket_path);
            return None;
        }

        let dispatch_spawn = std::thread::Builder::new()
            .name("manis-control-dispatch".to_owned())
            .spawn(move || {
                while let Ok((request, reply_tx)) = rx.recv_blocking() {
                    let response = handler(request);
                    let _ = reply_tx.send_blocking(response);
                }
            });

        if let Err(error) = dispatch_spawn {
            record_event(
                LogLevel::Warn,
                "control_api.dispatch_thread_failed",
                error.to_string(),
            );
            shutdown_tx.close();
            let _ = fs::remove_file(&socket_path);
            return None;
        }

        Some(ControlServerHandle {
            socket_path,
            shutdown_tx,
        })
    }

    fn prepare_socket_path(directory: &Path) -> Option<PathBuf> {
        if !directory.is_absolute() {
            return None;
        }
        if fs::create_dir_all(directory).is_err() {
            return None;
        }
        let dir_meta = fs::symlink_metadata(directory).ok()?;
        if dir_meta.file_type().is_symlink() || !dir_meta.is_dir() {
            return None;
        }
        let _ = fs::set_permissions(directory, fs::Permissions::from_mode(0o700));
        let path = socket_path_in(directory);
        if let Ok(meta) = fs::symlink_metadata(&path) {
            if meta.file_type().is_symlink() || !meta.file_type().is_socket() {
                return None;
            }
            // Remove stale socket left by an earlier crash.
            fs::remove_file(&path).ok()?;
        }
        Some(path)
    }

    async fn handle_connection(
        mut stream: AsyncUnixStream,
        queue: &async_channel::Sender<PendingControlCall>,
    ) {
        let mut line = String::new();
        let read_result = {
            let mut reader = AsyncBufReader::new(stream.clone().take(MAX_REQUEST_BYTES + 1));
            reader.read_line(&mut line).await
        };
        let response = match read_result {
            Ok(0) => return,
            Ok(_) if line.len() as u64 > MAX_REQUEST_BYTES => ControlResponse::err(
                ResponseSource::LiveDaemon,
                "request_too_large",
                "control request exceeds 1 MiB limit",
            ),
            Ok(_) => match serde_json::from_str::<ControlRequest>(line.trim()) {
                Ok(request) => {
                    let (reply_tx, reply_rx) = async_channel::bounded(1);
                    if queue.send((request, reply_tx)).await.is_ok() {
                        reply_rx.recv().await.unwrap_or_else(|_| {
                            ControlResponse::err(
                                ResponseSource::LiveDaemon,
                                "daemon_shutting_down",
                                "Manis daemon stopped before answering request",
                            )
                        })
                    } else {
                        ControlResponse::err(
                            ResponseSource::LiveDaemon,
                            "daemon_shutting_down",
                            "Manis daemon is shutting down",
                        )
                    }
                }
                Err(error) => ControlResponse::err(
                    ResponseSource::LiveDaemon,
                    "invalid_request",
                    error.to_string(),
                ),
            },
            Err(error) => {
                ControlResponse::err(ResponseSource::LiveDaemon, "io_error", error.to_string())
            }
        };

        if let Ok(mut encoded) = serde_json::to_string(&response) {
            encoded.push('\n');
            let _ = stream.write_all(encoded.as_bytes()).await;
            let _ = stream.flush().await;
        }
    }

    /// Sends one JSON-line request over the local Unix-domain control socket.
    ///
    /// # Errors
    ///
    /// Returns a [`TransportError`] if the daemon socket is missing, fails safety checks,
    /// times out, exceeds size bounds, or returns malformed JSON.
    pub fn send_request(
        directory: &Path,
        request: &ControlRequest,
    ) -> Result<ControlResponse, super::TransportError> {
        use std::io::ErrorKind;

        use super::TransportError;

        const MAX_RESPONSE_BYTES: u64 = 4 * 1024 * 1024;

        let path = socket_path_in(directory);
        let meta = match fs::symlink_metadata(&path) {
            Ok(meta) => meta,
            Err(error) if error.kind() == ErrorKind::NotFound => {
                return Err(TransportError::DaemonNotRunning(error.to_string()));
            }
            Err(error) => return Err(TransportError::Io(error.to_string())),
        };
        if meta.file_type().is_symlink() || !meta.file_type().is_socket() {
            return Err(TransportError::SecurityViolation(
                "control socket path is not a local socket".to_owned(),
            ));
        }
        let mut stream = UnixStream::connect(&path).map_err(|error| match error.kind() {
            ErrorKind::NotFound | ErrorKind::ConnectionRefused => {
                TransportError::DaemonNotRunning(error.to_string())
            }
            ErrorKind::TimedOut | ErrorKind::WouldBlock => {
                TransportError::Timeout(error.to_string())
            }
            _ => TransportError::Io(error.to_string()),
        })?;
        let _ = stream.set_read_timeout(Some(SOCKET_IO_TIMEOUT));
        let _ = stream.set_write_timeout(Some(SOCKET_IO_TIMEOUT));
        let mut payload = serde_json::to_string(request)
            .map_err(|error| TransportError::Protocol(error.to_string()))?;
        payload.push('\n');
        let map_io = |error: std::io::Error| match error.kind() {
            ErrorKind::TimedOut | ErrorKind::WouldBlock => {
                TransportError::Timeout(error.to_string())
            }
            _ => TransportError::Io(error.to_string()),
        };
        stream.write_all(payload.as_bytes()).map_err(map_io)?;
        stream.flush().map_err(map_io)?;

        let mut response_line = String::new();
        let mut reader = BufReader::new(stream.take(MAX_RESPONSE_BYTES + 1));
        reader.read_line(&mut response_line).map_err(map_io)?;
        if response_line.len() as u64 > MAX_RESPONSE_BYTES {
            return Err(TransportError::ResponseTooLarge);
        }
        serde_json::from_str::<ControlResponse>(response_line.trim())
            .map_err(|error| TransportError::Protocol(error.to_string()))
    }
}

#[cfg(unix)]
pub use unix_impl::{ControlServerHandle, send_request, start_server};

#[cfg(not(unix))]
/// Placeholder guard on platforms without Unix-domain control sockets.
pub struct ControlServerHandle;

#[cfg(not(unix))]
#[must_use]
pub fn start_server<F>(_directory: &std::path::Path, _handler: F) -> Option<ControlServerHandle>
where
    F: Fn(super::protocol::ControlRequest) -> super::protocol::ControlResponse
        + Send
        + Sync
        + 'static,
{
    None
}

#[cfg(not(unix))]
/// Sends one request to the local daemon (unsupported on non-Unix platforms).
///
/// # Errors
///
/// Always returns [`TransportError::DaemonNotRunning`] on non-Unix platforms.
pub fn send_request(
    _directory: &std::path::Path,
    _request: &super::protocol::ControlRequest,
) -> Result<super::protocol::ControlResponse, TransportError> {
    Err(TransportError::DaemonNotRunning(
        "live control socket is only supported on Unix platforms".to_owned(),
    ))
}
