//! Minimal SCPI client helpers.
//!
//! The Rigol driver uses this client for line-based text commands and for IEEE
//! 488.2 style binary block transfers such as screenshots and waveform data.

use std::time::{Duration, Instant};

use thiserror::Error;

use crate::transport::tcp::{TcpConnection, TcpError};

#[derive(Debug, Error)]
pub enum ScpiError {
    #[error(transparent)]
    Transport(#[from] TcpError),
    #[error("binary transfer parse failure: {0}")]
    BinaryParse(String),
}

pub type Result<T> = std::result::Result<T, ScpiError>;

pub struct ScpiClient {
    conn: TcpConnection,
}

impl ScpiClient {
    pub fn new(conn: TcpConnection) -> Self {
        Self { conn }
    }

    pub fn command(&mut self, cmd: &str) -> Result<()> {
        tracing::debug!(cmd, "SCPI command");
        self.conn.send(cmd.as_bytes())?;
        Ok(())
    }

    pub fn query_text(&mut self, cmd: &str) -> Result<String> {
        let started = Instant::now();
        self.conn.send(cmd.as_bytes())?;
        let response = match self.conn.receive_line() {
            Ok(response) => response,
            Err(error @ TcpError::Timeout(_)) => {
                let _ = self.conn.drain();
                return Err(ScpiError::Transport(error));
            }
            Err(error) => return Err(ScpiError::Transport(error)),
        };
        tracing::debug!(
            cmd,
            duration_ms = started.elapsed().as_millis() as u64,
            response_len = response.len(),
            "SCPI query"
        );
        Ok(response)
    }

    /// The next line, without a send: a reply that arrives after the one `query_text` read,
    /// within the connection's timeout.
    pub fn read_line(&mut self) -> Result<String> {
        Ok(self.conn.receive_line()?)
    }

    /// Drops what arrives within 100 ms (`TcpConnection::drain`), as `query_text` does after a
    /// deadline.
    pub fn drain(&mut self) -> Result<()> {
        Ok(self.conn.drain()?)
    }

    /// The payload of the binary block that `cmd` asks for; a block whose header names more than
    /// `max_len` bytes is an error before any of them is read.
    pub fn query_binary_block(&mut self, cmd: &str, max_len: usize) -> Result<Vec<u8>> {
        let started = Instant::now();
        self.conn.send(cmd.as_bytes())?;

        // Binary responses use the `#<digits><len><payload>` block framing
        // defined by SCPI/IEEE 488.2.
        let hash = self.conn.receive_byte()?;
        if hash != b'#' {
            return Err(ScpiError::BinaryParse(format!(
                "expected '#', got 0x{hash:02X}"
            )));
        }

        let digits = self.conn.receive_byte()?;
        let count = (digits as char)
            .to_digit(10)
            .ok_or_else(|| ScpiError::BinaryParse(format!("expected digit, got 0x{digits:02X}")))?
            as usize;
        if !(1..=9).contains(&count) {
            return Err(ScpiError::BinaryParse(format!(
                "length digit count must be 1..=9, got {count}"
            )));
        }

        let len_str = String::from_utf8(self.conn.receive_bytes(count)?)
            .map_err(|error| ScpiError::BinaryParse(format!("length field not UTF-8: {error}")))?;
        let payload_len: usize = len_str.parse().map_err(|error| {
            ScpiError::BinaryParse(format!("invalid length '{len_str}': {error}"))
        })?;
        if payload_len > max_len {
            return Err(ScpiError::BinaryParse(format!(
                "block of {payload_len} bytes, more than the {max_len} expected"
            )));
        }

        let payload = self.conn.receive_bytes(payload_len)?;
        let _ = self.conn.receive_byte();

        tracing::debug!(
            cmd,
            data_bytes = payload_len,
            duration_ms = started.elapsed().as_millis() as u64,
            "SCPI binary query"
        );

        Ok(payload)
    }

    pub fn with_timeout<T, F>(&mut self, timeout: Duration, f: F) -> Result<T>
    where
        F: FnOnce(&mut Self) -> Result<T>,
    {
        let saved = self.conn.timeout();
        // Certain operations such as screenshots and waveform fetches are much
        // slower than simple status reads, so callers can temporarily widen the
        // transport timeout without rebuilding the client.
        self.conn.set_timeout(timeout)?;
        let result = f(self);
        self.conn.set_timeout(saved)?;
        result
    }
}

#[cfg(test)]
mod tests {
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::thread;
    use std::time::{Duration, Instant};

    use super::{ScpiClient, ScpiError};
    use crate::transport::tcp::{TcpConnection, TcpError};

    /// A client on a connection whose peer answers the first line with `reply` and keeps the
    /// connection until the client closes it.
    fn connected(reply: &'static [u8]) -> (ScpiClient, thread::JoinHandle<()>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let peer = thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            // No read waits for ever, also when the client under test changes.
            stream
                .set_read_timeout(Some(Duration::from_secs(10)))
                .unwrap();
            let mut buf = [0_u8; 64];
            let _ = stream.read(&mut buf);
            let _ = stream.write_all(reply);
            let _ = stream.read(&mut buf);
        });
        let connection = TcpConnection::connect("127.0.0.1", port, Duration::from_secs(5)).unwrap();
        (ScpiClient::new(connection), peer)
    }

    #[test]
    fn a_block_longer_than_its_caller_allows_is_an_error_before_it_is_read() {
        // The header names 100 MB, and no byte of them comes: the client must not wait for them.
        let (mut client, peer) = connected(b"#9100000000");
        let block = client.query_binary_block(":DISPlay:DATA? PNG", 1000);
        assert!(
            matches!(&block, Err(ScpiError::BinaryParse(text)) if text.contains("100000000")),
            "{block:?}"
        );
        drop(client);
        peer.join().unwrap();

        let (mut client, peer) = connected(b"#14abcd\n");
        assert_eq!(
            client.query_binary_block(":WAVeform:DATA?", 4).unwrap(),
            b"abcd"
        );
        drop(client);
        peer.join().unwrap();
    }

    #[test]
    fn a_line_is_read_without_a_send_and_the_rest_is_drained() {
        // A late reply, then the one the caller waits for, then a line nobody asked for, all in
        // one write.
        let (mut client, peer) = connected(b"late\nidentity\ntail\n");
        assert_eq!(client.query_text("*IDN?").unwrap(), "late");
        assert_eq!(client.read_line().unwrap(), "identity");
        client.drain().unwrap();
        let started = Instant::now();
        let short = Duration::from_millis(300);
        let after = client.with_timeout(short, |client| client.read_line());
        assert!(
            matches!(&after, Err(ScpiError::Transport(TcpError::Timeout(_)))),
            "{after:?}"
        );
        assert!(started.elapsed() < Duration::from_secs(3), "{after:?}");
        drop(client);
        peer.join().unwrap();
    }
}
