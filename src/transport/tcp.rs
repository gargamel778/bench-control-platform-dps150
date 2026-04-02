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
        self.stream.write_all(data)?;
        if !data.ends_with(b"\n") {
            // Most SCPI instruments expect newline-terminated commands, so the
            // transport normalizes callers that pass raw command bytes.
            self.stream.write_all(b"\n")?;
        }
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
