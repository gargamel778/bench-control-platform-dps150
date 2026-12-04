//! TCP transport wrapper for line-based SCPI communication.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::time::{Duration, Instant};

use thiserror::Error;

#[derive(Debug, Error)]
pub enum TcpError {
    #[error("connection failed: {0}")]
    ConnectionFailed(String),
    #[error("timeout: {0}")]
    Timeout(String),
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
    /// A reply line went on past `MAX_LINE` bytes without its line feed.
    #[error("reply line longer than {0} bytes")]
    LineTooLong(usize),
}

/// The longest reply line `receive_line` takes, without its line end. The longest line the app's
/// own queries get is the scope's waveform preamble, ten numbers in about 100 bytes; the
/// multimeter's are shorter. The scope's SCPI console may ask for anything, such as a screen
/// record of 1000 points as text, at most about 16 bytes a point: 64 KiB leaves room above that,
/// and a peer that sends no line feed cannot fill the memory.
pub const MAX_LINE: usize = 64 * 1024;

pub type Result<T> = std::result::Result<T, TcpError>;

pub struct TcpConnection {
    stream: TcpStream,
    reader: BufReader<TcpStream>,
    timeout: Duration,
}

impl TcpConnection {
    /// Opens a TCP connection with the same timeout applied to connect, read,
    /// and write operations.
    pub fn connect(host: &str, port: u16, timeout: Duration) -> Result<Self> {
        let addr = format!("{host}:{port}");
        let socket_addr = addr
            .to_socket_addrs()
            .map_err(|error| TcpError::ConnectionFailed(format!("{addr}: {error}")))?
            .next()
            .ok_or_else(|| TcpError::ConnectionFailed(format!("{addr}: no addresses resolved")))?;

        let stream = TcpStream::connect_timeout(&socket_addr, timeout).map_err(|error| {
            if error.kind() == std::io::ErrorKind::TimedOut {
                TcpError::Timeout(format!("connecting to {addr}"))
            } else {
                TcpError::ConnectionFailed(format!("{addr}: {error}"))
            }
        })?;

        stream.set_read_timeout(Some(timeout))?;
        stream.set_write_timeout(Some(timeout))?;
        let reader = BufReader::new(stream.try_clone()?);

        Ok(Self {
            stream,
            reader,
            timeout,
        })
    }

    pub fn send(&mut self, data: &[u8]) -> Result<()> {
        // Most SCPI instruments expect newline-terminated commands, so the
        // transport normalizes callers that pass raw command bytes. The command
        // and its newline leave in one write: an instrument may take a newline
        // that arrives in a packet of its own as an empty, faulty command, and
        // a multimeter beeps at each one.
        let mut line = data.to_vec();
        if !line.ends_with(b"\n") {
            line.push(b'\n');
        }
        self.stream.write_all(&line)?;
        self.stream.flush()?;
        Ok(())
    }

    /// The next line, without its line end. The whole line has to arrive within the timeout,
    /// and it may be at most `MAX_LINE` bytes long.
    pub fn receive_line(&mut self) -> Result<String> {
        let deadline = Instant::now() + self.timeout;
        let line = self.read_line_until(deadline);
        // Each read waited at most what was left of the deadline.
        self.stream.set_read_timeout(Some(self.timeout))?;
        let line = String::from_utf8(line?)
            .map_err(|error| std::io::Error::new(std::io::ErrorKind::InvalidData, error))?;
        Ok(line.trim_end_matches(['\r', '\n']).to_string())
    }

    /// The bytes up to and with the next line feed, read before `deadline`.
    fn read_line_until(&mut self, deadline: Instant) -> Result<Vec<u8>> {
        let mut line = Vec::new();
        loop {
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return Err(TcpError::Timeout("reading response".to_string()));
            }
            // The reader reads from a clone of the stream, the same socket.
            self.stream.set_read_timeout(Some(left))?;
            let available = match self.reader.fill_buf() {
                Ok(available) => available,
                Err(error) if error.kind() == std::io::ErrorKind::Interrupted => continue,
                Err(error) => return Err(map_timeout(error)),
            };
            if available.is_empty() {
                return Err(TcpError::ConnectionFailed(
                    "connection closed by instrument".to_string(),
                ));
            }
            let end = available.iter().position(|byte| *byte == b'\n');
            let taken = end.map_or(available.len(), |end| end + 1);
            line.extend_from_slice(&available[..taken]);
            self.reader.consume(taken);
            let text = line.strip_suffix(b"\n").unwrap_or(&line);
            let text = text.strip_suffix(b"\r").unwrap_or(text);
            if text.len() > MAX_LINE {
                return Err(TcpError::LineTooLong(MAX_LINE));
            }
            if end.is_some() {
                return Ok(line);
            }
        }
    }

    pub fn receive_bytes(&mut self, count: usize) -> Result<Vec<u8>> {
        let mut buf = vec![0_u8; count];
        self.reader.read_exact(&mut buf).map_err(map_timeout)?;
        Ok(buf)
    }

    pub fn receive_byte(&mut self) -> Result<u8> {
        Ok(self.receive_bytes(1)?[0])
    }

    pub fn drain(&mut self) -> Result<()> {
        let short = Duration::from_millis(100);
        self.stream.set_read_timeout(Some(short))?;
        let mut buf = [0_u8; 4096];
        loop {
            match self.reader.read(&mut buf) {
                Ok(0) => break,
                Ok(_) => {}
                Err(error)
                    if error.kind() == std::io::ErrorKind::TimedOut
                        || error.kind() == std::io::ErrorKind::WouldBlock =>
                {
                    break;
                }
                Err(error) => return Err(TcpError::Io(error)),
            }
        }
        self.stream.set_read_timeout(Some(self.timeout))?;
        Ok(())
    }

    pub fn timeout(&self) -> Duration {
        self.timeout
    }

    pub fn set_timeout(&mut self, timeout: Duration) -> Result<()> {
        self.timeout = timeout;
        self.stream.set_read_timeout(Some(timeout))?;
        self.stream.set_write_timeout(Some(timeout))?;
        Ok(())
    }
}

fn map_timeout(error: std::io::Error) -> TcpError {
    if error.kind() == std::io::ErrorKind::TimedOut
        || error.kind() == std::io::ErrorKind::WouldBlock
    {
        TcpError::Timeout("reading response".to_string())
    } else {
        TcpError::Io(error)
    }
}

#[cfg(test)]
mod tests {
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::thread;
    use std::time::Duration;

    use super::{MAX_LINE, TcpConnection, TcpError};

    /// How many queries the test sends, each answered before the next leaves.
    const QUERIES: usize = 20;

    #[test]
    fn a_command_and_the_newline_it_gets_leave_in_one_write() {
        // Each query is answered only once its whole line has arrived, and before the next one
        // leaves, so the listener's first read of a query holds what the client's first write
        // sent. A newline in a write of its own arrives after that read, the more surely as the
        // client holds a small second write back until the first is acknowledged.
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let instrument = thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut first_reads = Vec::new();
            for _ in 0..QUERIES {
                let mut buf = [0_u8; 64];
                let count = stream.read(&mut buf).unwrap();
                let mut line = buf[..count].to_vec();
                first_reads.push(String::from_utf8_lossy(&line).into_owned());
                while !line.ends_with(b"\n") {
                    let count = stream.read(&mut buf).unwrap();
                    assert!(count > 0, "the client closed the connection inside a line");
                    line.extend_from_slice(&buf[..count]);
                }
                stream.write_all(b"1\n").unwrap();
            }
            first_reads
        });
        let timeout = Duration::from_secs(5);
        let mut connection = TcpConnection::connect("127.0.0.1", port, timeout).unwrap();
        for _ in 0..QUERIES {
            connection.send(b"*IDN?").unwrap();
            assert_eq!(connection.receive_line().unwrap(), "1");
        }
        let first_reads = instrument.join().unwrap();
        assert!(
            first_reads.iter().all(|read| read == "*IDN?\n"),
            "{first_reads:?}"
        );
    }

    /// A listener on a free local port whose one connection gets `reply` once a line has
    /// arrived, a byte every `pause` (all at once when `pause` is zero); it keeps the connection
    /// until the client closes it.
    fn instrument(reply: Vec<u8>, pause: Duration) -> (u16, thread::JoinHandle<()>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let thread = thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            // No read waits for ever, also when the client under test changes.
            stream
                .set_read_timeout(Some(Duration::from_secs(10)))
                .unwrap();
            let mut buf = [0_u8; 64];
            let _ = stream.read(&mut buf);
            if pause.is_zero() {
                let _ = stream.write_all(&reply);
            } else {
                for byte in reply {
                    if stream.write_all(&[byte]).is_err() {
                        return;
                    }
                    thread::sleep(pause);
                }
            }
            // Until the client closes the connection.
            let _ = stream.read(&mut buf);
        });
        (port, thread)
    }

    #[test]
    fn a_line_longer_than_the_cap_is_an_error() {
        for (length, fits) in [(MAX_LINE, true), (MAX_LINE + 1, false)] {
            let mut reply = vec![b'1'; length];
            reply.push(b'\n');
            let (port, instrument) = instrument(reply, Duration::ZERO);
            let timeout = Duration::from_secs(5);
            let mut connection = TcpConnection::connect("127.0.0.1", port, timeout).unwrap();
            connection.send(b"*IDN?").unwrap();
            let line = connection.receive_line();
            if fits {
                assert_eq!(line.unwrap().len(), MAX_LINE);
            } else {
                assert!(
                    matches!(&line, Err(TcpError::LineTooLong(MAX_LINE))),
                    "{length}: {line:?}"
                );
            }
            drop(connection);
            instrument.join().unwrap();
        }
    }

    #[test]
    fn a_line_has_one_deadline_for_the_whole_of_it() {
        // Each byte comes well within the timeout, the whole line long after it.
        let reply = b"RIGOL TECHNOLOGIES\n".to_vec();
        let (port, instrument) = instrument(reply, Duration::from_millis(100));
        let timeout = Duration::from_millis(500);
        let mut connection = TcpConnection::connect("127.0.0.1", port, timeout).unwrap();
        connection.send(b"*IDN?").unwrap();
        let line = connection.receive_line();
        assert!(matches!(&line, Err(TcpError::Timeout(_))), "{line:?}");
        // The timeout is back for the next line.
        assert_eq!(connection.timeout(), timeout);
        drop(connection);
        instrument.join().unwrap();
    }
}
