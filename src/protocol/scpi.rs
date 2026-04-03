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

    pub fn query_binary_block(&mut self, cmd: &str) -> Result<Vec<u8>> {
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
