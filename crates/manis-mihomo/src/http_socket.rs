//! Socket I/O only: ureq owns HTTP framing, parsing, and chunk decoding.
//!
//! A one-shot connector cannot fall back to TCP, a proxy, or a redirected destination. Keep
//! ureq's unversioned extension API confined here and test it whenever the pinned version changes.

#[cfg(windows)]
use std::fs::File;
use std::io::{self, Read, Write};
use std::net::TcpStream;
#[cfg(unix)]
use std::os::unix::net::UnixStream;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use ureq::unversioned::resolver::{ResolvedSocketAddrs, Resolver};
use ureq::unversioned::transport::{
    Buffers, ConnectionDetails, Connector, LazyBuffers, NextTimeout, Transport,
};

const CANCEL_POLL: Duration = Duration::from_millis(100);

#[derive(Debug)]
pub(crate) enum Socket {
    Tcp(TcpStream),
    #[cfg(unix)]
    Unix(UnixStream),
    #[cfg(windows)]
    NamedPipe(File),
}

impl Socket {
    fn read_timeout(&self, timeout: Option<Duration>) -> io::Result<()> {
        match self {
            Self::Tcp(stream) => stream.set_read_timeout(timeout),
            #[cfg(unix)]
            Self::Unix(stream) => stream.set_read_timeout(timeout),
            #[cfg(windows)]
            Self::NamedPipe(_) => Ok(()),
        }
    }

    fn read_with_timeout(
        &mut self,
        bytes: &mut [u8],
        timeout: Option<Duration>,
    ) -> io::Result<usize> {
        let result = self.read_timeout(timeout);
        #[cfg(target_os = "macos")]
        if let (Self::Unix(stream), Err(error)) = (&mut *self, &result)
            && error.kind() == io::ErrorKind::InvalidInput
            && !timeout.is_some_and(|value| value.is_zero())
        {
            // Darwin rejects SO_RCVTIMEO once a Unix peer has closed, even if
            // response bytes remain buffered. Drain them without risking a
            // blocking read; an empty open socket must still report the error.
            stream.set_nonblocking(true)?;
            let read = stream.read(bytes);
            stream.set_nonblocking(false)?;
            return match read {
                Err(error) if error.kind() == io::ErrorKind::WouldBlock => Err(result.unwrap_err()),
                read => read,
            };
        }
        result?;
        self.read(bytes)
    }

    fn write_timeout(&self, timeout: Option<Duration>) -> io::Result<()> {
        match self {
            Self::Tcp(stream) => stream.set_write_timeout(timeout),
            #[cfg(unix)]
            Self::Unix(stream) => stream.set_write_timeout(timeout),
            #[cfg(windows)]
            Self::NamedPipe(_) => Ok(()),
        }
    }
}

impl Read for Socket {
    fn read(&mut self, bytes: &mut [u8]) -> io::Result<usize> {
        match self {
            Self::Tcp(stream) => stream.read(bytes),
            #[cfg(unix)]
            Self::Unix(stream) => stream.read(bytes),
            #[cfg(windows)]
            Self::NamedPipe(file) => file.read(bytes),
        }
    }
}

impl Write for Socket {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        match self {
            Self::Tcp(stream) => stream.write(bytes),
            #[cfg(unix)]
            Self::Unix(stream) => stream.write(bytes),
            #[cfg(windows)]
            Self::NamedPipe(file) => file.write(bytes),
        }
    }

    fn flush(&mut self) -> io::Result<()> {
        match self {
            Self::Tcp(stream) => stream.flush(),
            #[cfg(unix)]
            Self::Unix(stream) => stream.flush(),
            #[cfg(windows)]
            Self::NamedPipe(file) => file.flush(),
        }
    }
}

/// No DNS lookup is needed: the caller has already opened the validated local socket.
#[derive(Debug)]
struct ConnectedResolver;

impl Resolver for ConnectedResolver {
    fn resolve(
        &self,
        _uri: &ureq::http::Uri,
        _config: &ureq::config::Config,
        _timeout: NextTimeout,
    ) -> Result<ResolvedSocketAddrs, ureq::Error> {
        let mut addresses = self.empty();
        addresses.push(([127, 0, 0, 1], 0).into());
        Ok(addresses)
    }
}

#[derive(Debug)]
struct ConnectedSocket(Mutex<Option<SocketTransport>>);

impl Connector for ConnectedSocket {
    type Out = SocketTransport;

    fn connect(
        &self,
        _details: &ConnectionDetails,
        _chained: Option<()>,
    ) -> Result<Option<Self::Out>, ureq::Error> {
        self.0
            .lock()
            .map_err(|_| ureq::Error::ConnectionFailed)?
            .take()
            .map(Some)
            .ok_or(ureq::Error::ConnectionFailed)
    }
}

struct SocketTransport {
    socket: Socket,
    buffers: LazyBuffers,
    cancelled: Option<Arc<AtomicBool>>,
    response_timeout: Option<Duration>,
    response_deadline: Option<Instant>,
    response_headers_done: bool,
}

impl std::fmt::Debug for SocketTransport {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // Wire buffers can contain controller credentials; never expose them through Debug.
        formatter
            .debug_struct("SocketTransport")
            .field("socket", &self.socket)
            .field("cancellable", &self.cancelled.is_some())
            .finish_non_exhaustive()
    }
}

impl Transport for SocketTransport {
    fn buffers(&mut self) -> &mut dyn Buffers {
        &mut self.buffers
    }

    fn transmit_output(&mut self, amount: usize, timeout: NextTimeout) -> Result<(), ureq::Error> {
        self.socket.write_timeout(timeout.not_zero().map(|t| *t))?;
        self.socket.write_all(&self.buffers.output()[..amount])?;
        Ok(())
    }

    fn await_input(&mut self, timeout: NextTimeout) -> Result<bool, ureq::Error> {
        let started = Instant::now();
        // ureq carries the preceding send-phase deadline into response reads. The
        // request has already been sent; that deadline must not cut off an idle
        // live stream. Anchor the receive budget so partial headers cannot keep
        // refreshing the response wait. Write deadlines still apply in
        // transmit_output above.
        let using_response_budget = !self.response_headers_done
            && matches!(
                timeout.reason,
                ureq::Timeout::SendRequest | ureq::Timeout::SendBody | ureq::Timeout::RecvResponse
            );
        let (budget, timeout_reason) = if using_response_budget {
            let deadline = self
                .response_timeout
                .map(|budget| *self.response_deadline.get_or_insert(started + budget));
            let remaining = deadline.map(|deadline| deadline.saturating_duration_since(started));
            (remaining, ureq::Timeout::RecvResponse)
        } else {
            (timeout.not_zero().map(|t| *t), timeout.reason)
        };
        loop {
            if self
                .cancelled
                .as_ref()
                .is_some_and(|flag| flag.load(Ordering::Relaxed))
            {
                // Not Interrupted: Read::read_to_end may automatically retry Interrupted.
                return Err(io::Error::from(io::ErrorKind::ConnectionAborted).into());
            }
            let remaining = match budget {
                Some(budget) => Some(
                    budget
                        .checked_sub(started.elapsed())
                        .filter(|remaining| !remaining.is_zero())
                        .ok_or(ureq::Error::Timeout(timeout_reason))?,
                ),
                None => None,
            };
            let poll = if self.cancelled.is_some() {
                Some(remaining.map_or(CANCEL_POLL, |left| left.min(CANCEL_POLL)))
            } else {
                remaining
            };
            match self
                .socket
                .read_with_timeout(self.buffers.input_append_buf(), poll)
            {
                Ok(amount) => {
                    self.buffers.input_appended(amount);
                    if !self.response_headers_done
                        && self
                            .buffers
                            .input()
                            .windows(4)
                            .any(|window| window == b"\r\n\r\n")
                    {
                        self.response_headers_done = true;
                        self.response_deadline = None;
                    }
                    return Ok(amount > 0);
                }
                Err(error)
                    if matches!(
                        error.kind(),
                        io::ErrorKind::TimedOut | io::ErrorKind::WouldBlock
                    ) =>
                {
                    // Remain inside this I/O call: ureq retains partially decoded headers/chunks.
                    if self.cancelled.is_none() {
                        return Err(ureq::Error::Timeout(timeout_reason));
                    }
                }
                Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
                Err(error) => return Err(error.into()),
            }
        }
    }

    fn is_open(&mut self) -> bool {
        false // Never pool/reuse a privileged controller connection.
    }
}

pub(crate) fn agent(
    socket: Socket,
    config: ureq::config::Config,
    cancelled: Option<Arc<AtomicBool>>,
) -> ureq::Agent {
    let transport = SocketTransport {
        socket,
        buffers: LazyBuffers::new(config.input_buffer_size(), config.output_buffer_size()),
        cancelled,
        response_timeout: config.timeouts().recv_response,
        response_deadline: None,
        response_headers_done: false,
    };
    ureq::Agent::with_parts(
        config,
        ConnectedSocket(Mutex::new(Some(transport))),
        ConnectedResolver,
    )
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    #[test]
    fn unix_response_remains_readable_after_peer_closes() {
        let (client, mut server) = UnixStream::pair().unwrap();
        server
            .set_write_timeout(Some(Duration::from_secs(1)))
            .unwrap();
        let body = vec![b'x'; 4 * 1024];
        server.write_all(&body).unwrap();
        drop(server);
        let mut socket = Socket::Unix(client);
        let mut received = Vec::new();
        let mut buffer = [0; 1024];
        loop {
            let amount = socket
                .read_with_timeout(&mut buffer, Some(CANCEL_POLL))
                .expect("peer EOF must not discard buffered response bytes");
            if amount == 0 {
                break;
            }
            received.extend_from_slice(&buffer[..amount]);
        }
        assert_eq!(received, body);
    }

    #[test]
    fn open_unix_socket_still_enforces_read_timeout() {
        let (client, _server) = UnixStream::pair().unwrap();
        let mut socket = Socket::Unix(client);
        let mut buffer = [0; 1];
        let started = Instant::now();
        let error = socket
            .read_with_timeout(&mut buffer, Some(Duration::from_millis(20)))
            .unwrap_err();
        assert!(matches!(
            error.kind(),
            io::ErrorKind::TimedOut | io::ErrorKind::WouldBlock
        ));
        assert!(started.elapsed() < Duration::from_secs(1));
        assert_eq!(
            socket
                .read_with_timeout(&mut buffer, Some(Duration::ZERO))
                .unwrap_err()
                .kind(),
            io::ErrorKind::InvalidInput
        );
    }
}
