//! TCP transport wrapper for line-based SCPI communication.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::time::Duration;

use thiserror::Error;

#[derive(Debug, Error)]
pub enum TcpError {
    #[error("connection failed: {0}")]
    ConnectionFailed(String),
    #[error("timeout: {0}")]
    Timeout(String),
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
}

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

    pub fn receive_line(&mut self) -> Result<String> {
        let mut line = String::new();
        let count = self.reader.read_line(&mut line).map_err(map_timeout)?;
        if count == 0 {
            return Err(TcpError::ConnectionFailed(
                "connection closed by instrument".to_string(),
            ));
        }
        Ok(line.trim_end_matches(['\r', '\n']).to_string())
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

    use super::TcpConnection;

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
}
