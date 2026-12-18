//! Sends one request to termx and reads its response, within a deadline.
//!
//! Everything happens on a thread of its own, and the caller waits for it
//! at most the time it gives: a termx that is busy, stuck or gone costs the
//! caller that time and nothing more. The thread is left behind when it
//! does not finish in time, which is fine for the short-lived programs
//! that use this (they exit right after).

use std::io::{self, BufRead, BufReader, Read, Write};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

use crate::{MAX_RESPONSE_BYTES, Response};

/// Why a request got no response.
#[derive(Debug)]
pub enum ClientError {
    /// termx could not be reached or the connection failed.
    Io(io::Error),
    /// termx did not answer within the deadline.
    TimedOut,
    /// The answer was not a response.
    Malformed,
    /// The caller gave up before termx answered.
    Cancelled,
}

impl std::fmt::Display for ClientError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Io(error) => write!(f, "{error}"),
            Self::TimedOut => f.write_str("termx did not answer in time"),
            Self::Malformed => f.write_str("termx sent something that is not a response"),
            Self::Cancelled => f.write_str("cancelled"),
        }
    }
}

impl std::error::Error for ClientError {}

/// Sends `line` (one request, newline included) to the socket at
/// `address` and returns the response, or gives up after `timeout`.
///
/// # Errors
///
/// [`ClientError`] when termx cannot be reached, does not answer in time,
/// or answers something else than a response.
pub fn send(address: &str, line: Vec<u8>, timeout: Duration) -> Result<Response, ClientError> {
    let deadline = Instant::now() + timeout;
    let (sender, receiver) = mpsc::channel();
    let address = address.to_owned();
    thread::Builder::new()
        .name("termx-client".to_owned())
        .spawn(move || {
            let _ = sender.send(exchange(&address, &line, deadline));
        })
        .map_err(ClientError::Io)?;
    receiver
        .recv_timeout(deadline.saturating_duration_since(Instant::now()))
        .map_err(|_| ClientError::TimedOut)?
}

/// As [`send`], but gives up as soon as `cancel` is set: the connection is
/// then closed, so that termx sees the client leave and stops what it does
/// for it, and the answer is [`ClientError::Cancelled`]. On macOS and Linux
/// the socket is shut down; on Windows the read of the thread that holds the
/// pipe is cancelled (`CancelSynchronousIo`), which ends it and closes the
/// pipe.
///
/// # Errors
///
/// Those of [`send`], and [`ClientError::Cancelled`].
pub fn send_cancellable(
    address: &str,
    line: Vec<u8>,
    timeout: Duration,
    cancel: &AtomicBool,
) -> Result<Response, ClientError> {
    /// How often `cancel` is looked at.
    const LOOK: Duration = Duration::from_millis(50);
    let deadline = Instant::now() + timeout;
    let (sender, receiver) = mpsc::channel();
    #[cfg(unix)]
    let (stream_sender, stream_receiver) = mpsc::channel::<std::os::unix::net::UnixStream>();
    let address = address.to_owned();
    #[cfg_attr(not(windows), allow(unused_variables))]
    let thread = thread::Builder::new()
        .name("termx-client".to_owned())
        .spawn(move || {
            let answer = connect(&address, deadline)
                .map_err(ClientError::Io)
                .and_then(|stream| {
                    #[cfg(unix)]
                    if let Ok(clone) = stream.try_clone() {
                        let _ = stream_sender.send(clone);
                    }
                    exchange_on(stream, &line)
                });
            let _ = sender.send(answer);
        })
        .map_err(ClientError::Io)?;
    loop {
        let left = deadline.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return Err(ClientError::TimedOut);
        }
        match receiver.recv_timeout(left.min(LOOK)) {
            Ok(answer) => return answer,
            Err(mpsc::RecvTimeoutError::Disconnected) => return Err(ClientError::TimedOut),
            Err(mpsc::RecvTimeoutError::Timeout) => {}
        }
        if cancel.load(Ordering::Acquire) {
            #[cfg(unix)]
            if let Ok(stream) = stream_receiver.try_recv() {
                let _ = stream.shutdown(std::net::Shutdown::Both);
            }
            #[cfg(windows)]
            interrupt(&thread);
            return Err(ClientError::Cancelled);
        }
    }
}

/// Sends `line` (a request that streams, `eventsSubscribe`) to the socket
/// at `address`, and gives `on_line` each response line as it comes, until
/// it returns `false`, termx closes the connection, or `cancel` is set.
/// Connecting and the first line must come within `first`; after that the
/// stream may stay quiet as long as it likes.
///
/// # Errors
///
/// [`ClientError::Io`] when termx cannot be reached, [`ClientError::TimedOut`]
/// when it does not answer within `first`, [`ClientError::Malformed`] for a
/// line that is not a response, and [`ClientError::Cancelled`].
pub fn stream(
    address: &str,
    line: Vec<u8>,
    first: Duration,
    cancel: &AtomicBool,
    mut on_line: impl FnMut(Response) -> bool,
) -> Result<(), ClientError> {
    /// How often `cancel` is looked at.
    const LOOK: Duration = Duration::from_millis(50);
    let deadline = Instant::now() + first;
    let (sender, receiver) = mpsc::channel::<Result<Option<Response>, ClientError>>();
    #[cfg(unix)]
    let (stream_sender, stream_receiver) = mpsc::channel::<std::os::unix::net::UnixStream>();
    let address = address.to_owned();
    #[cfg_attr(not(windows), allow(unused_variables))]
    let thread = thread::Builder::new()
        .name("termx-client-stream".to_owned())
        .spawn(move || {
            let stream = match connect(&address, deadline) {
                Ok(stream) => stream,
                Err(error) => {
                    let _ = sender.send(Err(ClientError::Io(error)));
                    return;
                }
            };
            #[cfg(unix)]
            {
                // Quiet streams are fine once they started.
                let _ = stream.set_read_timeout(None);
                if let Ok(clone) = stream.try_clone() {
                    let _ = stream_sender.send(clone);
                }
            }
            let mut stream = stream;
            if let Err(error) = stream.write_all(&line).and_then(|()| stream.flush()) {
                let _ = sender.send(Err(ClientError::Io(error)));
                return;
            }
            let mut reader = BufReader::new(stream);
            loop {
                let mut answer = Vec::new();
                let read = (&mut reader)
                    .take(MAX_RESPONSE_BYTES as u64)
                    .read_until(b'\n', &mut answer);
                let message = match read {
                    Ok(0) => Ok(None),
                    Ok(_) => serde_json::from_slice(&answer)
                        .map(Some)
                        .map_err(|_| ClientError::Malformed),
                    Err(error) => Err(ClientError::Io(error)),
                };
                let last = !matches!(message, Ok(Some(_)));
                if sender.send(message).is_err() || last {
                    return;
                }
            }
        })
        .map_err(ClientError::Io)?;
    let close = || {
        #[cfg(unix)]
        if let Ok(stream) = stream_receiver.try_recv() {
            let _ = stream.shutdown(std::net::Shutdown::Both);
        }
        #[cfg(windows)]
        interrupt(&thread);
    };
    let mut started = false;
    loop {
        if cancel.load(Ordering::Acquire) {
            close();
            return Err(ClientError::Cancelled);
        }
        if !started && Instant::now() >= deadline {
            close();
            return Err(ClientError::TimedOut);
        }
        match receiver.recv_timeout(LOOK) {
            Ok(Ok(Some(response))) => {
                started = true;
                if !on_line(response) {
                    close();
                    return Ok(());
                }
            }
            Ok(Ok(None)) | Err(mpsc::RecvTimeoutError::Disconnected) => return Ok(()),
            Ok(Err(error)) => return Err(error),
            Err(mpsc::RecvTimeoutError::Timeout) => {}
        }
    }
}

/// Cancels the I/O `thread` is blocked in, until it ends: a synchronous
/// read of a pipe cannot be stopped otherwise. A cancel can come before the
/// read starts, hence the retries; after a second the thread is left to
/// its deadline.
#[cfg(windows)]
#[allow(unsafe_code)]
fn interrupt(thread: &thread::JoinHandle<()>) {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::System::IO::CancelSynchronousIo;

    for _ in 0..100 {
        if thread.is_finished() {
            return;
        }
        // SAFETY: the handle is that of a thread that has not been joined,
        // so it is open; cancelling I/O it does not have is harmless.
        unsafe { CancelSynchronousIo(thread.as_raw_handle()) };
        thread::sleep(Duration::from_millis(10));
    }
}

/// Connects, writes the request and reads the response line.
fn exchange(address: &str, line: &[u8], deadline: Instant) -> Result<Response, ClientError> {
    exchange_on(connect(address, deadline).map_err(ClientError::Io)?, line)
}

/// Writes the request on `stream` and reads the response line.
fn exchange_on(mut stream: impl Read + Write, line: &[u8]) -> Result<Response, ClientError> {
    stream.write_all(line).map_err(ClientError::Io)?;
    stream.flush().map_err(ClientError::Io)?;
    let mut reader = BufReader::new(stream.take(MAX_RESPONSE_BYTES as u64));
    let mut answer = Vec::new();
    reader.read_until(b'\n', &mut answer).map_err(|error| {
        if matches!(
            error.kind(),
            io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut
        ) {
            ClientError::TimedOut
        } else {
            ClientError::Io(error)
        }
    })?;
    serde_json::from_slice(&answer).map_err(|_| ClientError::Malformed)
}

#[cfg(unix)]
fn connect(address: &str, deadline: Instant) -> io::Result<std::os::unix::net::UnixStream> {
    let stream = std::os::unix::net::UnixStream::connect(address)?;
    // The thread is abandoned at the deadline anyway; the timeouts only
    // keep it from lingering much longer.
    let left = deadline
        .saturating_duration_since(Instant::now())
        .max(Duration::from_millis(1));
    stream.set_read_timeout(Some(left))?;
    stream.set_write_timeout(Some(left))?;
    Ok(stream)
}

/// Opens the pipe. When every instance of the pipe is taken for a moment
/// (`ERROR_PIPE_BUSY`), tries again until the deadline.
#[cfg(windows)]
fn connect(address: &str, deadline: Instant) -> io::Result<std::fs::File> {
    /// `ERROR_PIPE_BUSY`.
    const PIPE_BUSY: i32 = 231;
    loop {
        match std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .open(address)
        {
            Err(error) if error.raw_os_error() == Some(PIPE_BUSY) && Instant::now() < deadline => {
                thread::sleep(Duration::from_millis(2));
            }
            other => return other,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_socket_that_does_not_exist_fails_at_once() {
        let dir = std::env::temp_dir().join("termx-no-such-socket");
        let address = if cfg!(windows) {
            r"\\.\pipe\termx-no-such-pipe-for-a-test".to_owned()
        } else {
            dir.join("none.sock").to_string_lossy().into_owned()
        };
        let started = Instant::now();

        let result = send(&address, b"{}\n".to_vec(), Duration::from_secs(5));

        assert!(matches!(result, Err(ClientError::Io(_))), "{result:?}");
        assert!(started.elapsed() < Duration::from_secs(2));
    }

    #[cfg(unix)]
    #[test]
    fn a_server_that_never_answers_costs_the_timeout_and_no_more() {
        let dir = tempdir();
        let path = dir.join("silent.sock");
        let listener = std::os::unix::net::UnixListener::bind(&path).unwrap();
        // Accepts, then holds the connection without answering.
        let holder = thread::spawn(move || listener.accept().map(|(stream, _)| stream));
        let started = Instant::now();

        let result = send(
            path.to_str().unwrap(),
            b"{}\n".to_vec(),
            Duration::from_millis(200),
        );

        assert!(matches!(result, Err(ClientError::TimedOut)), "{result:?}");
        assert!(started.elapsed() < Duration::from_secs(2));
        drop(holder.join());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[cfg(unix)]
    #[test]
    fn a_response_is_read_back() {
        let dir = tempdir();
        let path = dir.join("echo.sock");
        let listener = std::os::unix::net::UnixListener::bind(&path).unwrap();
        let server = thread::spawn(move || {
            let (stream, _) = listener.accept().unwrap();
            let mut reader = BufReader::new(stream);
            let mut line = Vec::new();
            reader.read_until(b'\n', &mut line).unwrap();
            reader
                .get_mut()
                .write_all(&Response::ok().to_line())
                .unwrap();
            line
        });

        let response = send(
            path.to_str().unwrap(),
            b"{\"op\":\"ping\"}\n".to_vec(),
            Duration::from_secs(10),
        )
        .unwrap();

        assert_eq!(response, Response::ok());
        assert_eq!(server.join().unwrap(), b"{\"op\":\"ping\"}\n");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[cfg(unix)]
    #[test]
    fn a_cancelled_request_closes_its_connection_at_once() {
        let dir = tempdir();
        let path = dir.join("slow.sock");
        let listener = std::os::unix::net::UnixListener::bind(&path).unwrap();
        // Reads the request, then waits for the client to leave.
        let server = thread::spawn(move || {
            let (stream, _) = listener.accept().unwrap();
            let mut reader = BufReader::new(stream);
            let mut line = Vec::new();
            reader.read_until(b'\n', &mut line).unwrap();
            let mut rest = Vec::new();
            reader.read_to_end(&mut rest).unwrap();
        });
        let cancel = std::sync::Arc::new(AtomicBool::new(false));
        let canceller = {
            let cancel = std::sync::Arc::clone(&cancel);
            thread::spawn(move || {
                thread::sleep(Duration::from_millis(100));
                cancel.store(true, Ordering::Release);
            })
        };
        let started = Instant::now();

        let result = send_cancellable(
            path.to_str().unwrap(),
            b"{}\n".to_vec(),
            Duration::from_secs(30),
            &cancel,
        );

        assert!(matches!(result, Err(ClientError::Cancelled)), "{result:?}");
        assert!(started.elapsed() < Duration::from_secs(5));
        // The server saw the connection end.
        server.join().unwrap();
        canceller.join().unwrap();
        let _ = std::fs::remove_dir_all(dir);
    }

    /// A directory of its own, short enough for a socket path.
    #[cfg(unix)]
    fn tempdir() -> std::path::PathBuf {
        use std::sync::atomic::{AtomicU32, Ordering};
        static COUNT: AtomicU32 = AtomicU32::new(0);
        let dir = std::path::PathBuf::from("/tmp").join(format!(
            "termx-client-{}-{}",
            std::process::id(),
            COUNT.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }
}
