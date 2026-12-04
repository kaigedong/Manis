#[derive(Debug, thiserror::Error)]
#[cfg_attr(not(unix), allow(dead_code))]
pub(crate) enum TransportError {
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
    pub(crate) const fn code(&self) -> &'static str {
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

    use gpui::{App, Entity, Global, Task};
    use smol::io::{
        AsyncBufReadExt as _, AsyncReadExt as _, AsyncWriteExt as _, BufReader as AsyncBufReader,
    };
    use smol::net::unix::{UnixListener as AsyncUnixListener, UnixStream as AsyncUnixStream};

    use crate::ManisApp;
    use crate::diagnostics::{LogLevel, record_event};

    use super::super::protocol::{ControlRequest, ControlResponse, ResponseSource};

    pub(super) const CONTROL_SOCKET_NAME: &str = "control.sock";
    const MAX_REQUEST_BYTES: u64 = 1024 * 1024;
    const MAX_CONCURRENT_CONNECTIONS: usize = 16;
    const CONTROL_QUEUE_CAPACITY: usize = 64;
    const SOCKET_IO_TIMEOUT: Duration = Duration::from_secs(5);

    type PendingControlCall = (ControlRequest, async_channel::Sender<ControlResponse>);

    struct ControlServerGuard {
        socket_path: PathBuf,
        _accept_task: Task<()>,
        _dispatch_task: Task<()>,
    }

    impl Drop for ControlServerGuard {
        fn drop(&mut self) {
            let _ = fs::remove_file(&self.socket_path);
        }
    }

    impl Global for ControlServerGuard {}

    pub(crate) fn socket_path_in(directory: &Path) -> PathBuf {
        directory.join(CONTROL_SOCKET_NAME)
    }

    pub(crate) fn install_in(directory: &Path, app: Entity<ManisApp>, cx: &mut App) {
        let Some(socket_path) = prepare_socket_path(directory) else {
            return;
        };
        let listener = match AsyncUnixListener::bind(&socket_path) {
            Ok(listener) => listener,
            Err(error) => {
                record_event(LogLevel::Warn, "control_api.bind_failed", error.to_string());
                return;
            }
        };
        if let Err(error) = fs::set_permissions(&socket_path, fs::Permissions::from_mode(0o600)) {
            record_event(
                LogLevel::Warn,
                "control_api.permissions_failed",
                error.to_string(),
            );
            let _ = fs::remove_file(&socket_path);
            return;
        }

        let (tx, rx) = async_channel::bounded::<PendingControlCall>(CONTROL_QUEUE_CAPACITY);
        let bg = cx.background_executor().clone();
        let bg_for_accept = bg.clone();
        let accept_task = bg.spawn(async move {
            let permits = Arc::new(async_channel::bounded::<()>(MAX_CONCURRENT_CONNECTIONS));
            loop {
                let Ok((stream, _)) = listener.accept().await else {
                    continue;
                };
                if permits.0.send(()).await.is_err() {
                    break;
                }
                let tx = tx.clone();
                let release = permits.1.clone();
                bg_for_accept
                    .spawn(async move {
                        handle_connection(stream, &tx).await;
                        let _ = release.try_recv();
                    })
                    .detach();
            }
        });

        let dispatch_task = cx.spawn(async move |cx| {
            while let Ok((request, reply_tx)) = rx.recv().await {
                let response = cx
                    .update(|cx| app.update(cx, |app, cx| app.handle_control_request(request, cx)));
                let _ = reply_tx.send(response).await;
            }
        });

        cx.set_global(ControlServerGuard {
            socket_path,
            _accept_task: accept_task,
            _dispatch_task: dispatch_task,
        });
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

    pub(crate) fn send_request(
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

    #[cfg(test)]
    pub(crate) fn spawn_test_socket_server(
        directory: &Path,
        handler: impl Fn(ControlRequest) -> ControlResponse + Send + Sync + 'static,
    ) -> Result<PathBuf, String> {
        let socket_path =
            prepare_socket_path(directory).ok_or_else(|| "invalid socket dir".to_owned())?;
        let listener = AsyncUnixListener::bind(&socket_path).map_err(|error| error.to_string())?;
        fs::set_permissions(&socket_path, fs::Permissions::from_mode(0o600))
            .map_err(|error| error.to_string())?;
        let (tx, rx) = async_channel::bounded::<PendingControlCall>(CONTROL_QUEUE_CAPACITY);
        std::thread::spawn(move || {
            smol::block_on(async move {
                while let Ok((stream, _)) = listener.accept().await {
                    let tx = tx.clone();
                    smol::spawn(async move {
                        handle_connection(stream, &tx).await;
                    })
                    .detach();
                }
            });
        });
        std::thread::spawn(move || {
            while let Ok((request, reply_tx)) = rx.recv_blocking() {
                let _ = reply_tx.send_blocking(handler(request));
            }
        });
        Ok(socket_path)
    }
}

#[cfg(all(unix, test))]
pub(crate) use unix_impl::spawn_test_socket_server;
#[cfg(unix)]
pub(crate) use unix_impl::{install_in, send_request};

#[cfg(not(unix))]
pub(crate) fn install_in(
    _directory: &std::path::Path,
    _app: gpui::Entity<crate::ManisApp>,
    _cx: &mut gpui::App,
) {
}

#[cfg(not(unix))]
pub(crate) fn send_request(
    _directory: &std::path::Path,
    _request: &super::protocol::ControlRequest,
) -> Result<super::protocol::ControlResponse, TransportError> {
    Err(TransportError::DaemonNotRunning(
        "live control socket is only supported on Unix platforms".to_owned(),
    ))
}
