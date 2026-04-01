use std::time::Duration;

use thiserror::Error;

use crate::devices::rigol::model::{
    AcquireType, InstrumentIdentity, MeasurementResult, RunState, WaveformPreamble,
};
use crate::protocol::scpi::{ScpiClient, ScpiError};
use crate::transport::tcp::TcpError;

#[derive(Debug, Error)]
pub enum RigolError {
    #[error(transparent)]
    Transport(#[from] TcpError),
    #[error(transparent)]
    Scpi(#[from] ScpiError),
    #[error("malformed response: {0}")]
    MalformedResponse(String),
}

pub type Result<T> = std::result::Result<T, RigolError>;

pub struct Dho900 {
    client: ScpiClient,
}

impl Dho900 {
    pub fn new(client: ScpiClient) -> Self {
        Self { client }
    }

    pub fn identify(&mut self) -> Result<InstrumentIdentity> {
        parse_identity_response(&self.client.query_text("*IDN?")?)
    }

    pub fn query_run_state(&mut self) -> Result<RunState> {
        Ok(parse_run_state_response(
            &self.client.query_text(":TRIGger:STATus?")?,
        ))
    }

    pub fn query_timebase_scale(&mut self) -> Result<f64> {
        parse_f64(&self.client.query_text(":TIMebase:MAIN:SCALe?")?)
    }

    pub fn query_timebase_offset(&mut self) -> Result<f64> {
        parse_f64(&self.client.query_text(":TIMebase:MAIN:OFFSet?")?)
    }

    pub fn query_channel_enabled(&mut self, channel: u8) -> Result<bool> {
        parse_bool(
            &self
                .client
                .query_text(&format!(":CHANnel{channel}:DISPlay?"))?,
        )
    }

    pub fn query_channel_scale(&mut self, channel: u8) -> Result<f64> {
        parse_f64(
            &self
                .client
                .query_text(&format!(":CHANnel{channel}:SCALe?"))?,
        )
    }

    pub fn query_channel_offset(&mut self, channel: u8) -> Result<f64> {
        parse_f64(
            &self
                .client
                .query_text(&format!(":CHANnel{channel}:OFFSet?"))?,
        )
    }

    pub fn query_channel_coupling(&mut self, channel: u8) -> Result<String> {
        Ok(self
            .client
            .query_text(&format!(":CHANnel{channel}:COUPling?"))?
            .trim()
            .to_string())
    }

    pub fn query_channel_probe(&mut self, channel: u8) -> Result<f64> {
        parse_f64(
            &self
                .client
                .query_text(&format!(":CHANnel{channel}:PROBe?"))?,
        )
    }

    pub fn query_acquire_type(&mut self) -> Result<AcquireType> {
        Ok(parse_acquire_type_response(
            &self.client.query_text(":ACQuire:TYPE?")?,
        ))
    }

    pub fn query_trigger_source(&mut self) -> Result<String> {
        Ok(self
            .client
            .query_text(":TRIGger:EDGe:SOURce?")?
            .trim()
            .to_string())
    }

    pub fn query_trigger_level(&mut self) -> Result<f64> {
        parse_f64(&self.client.query_text(":TRIGger:EDGe:LEVel?")?)
    }

    pub fn query_trigger_mode(&mut self) -> Result<String> {
        Ok(self
            .client
            .query_text(":TRIGger:SWEep?")?
            .trim()
            .to_string())
    }

    pub fn query_measurement(&mut self, item: &str, channel: u8) -> Result<MeasurementResult> {
        let cmd = format!(":MEASure:ITEM? {item},CHANnel{channel}");
        Ok(MeasurementResult {
            item: item.to_string(),
            channel,
            value: parse_f64(&self.client.query_text(&cmd)?)?,
        })
    }

    pub fn capture_screenshot(&mut self) -> Result<Vec<u8>> {
        self.client
            .with_timeout(Duration::from_secs(10), |client| {
                client.query_binary_block(":DISPlay:DATA?")
            })
            .map_err(Into::into)
    }

    pub fn stop(&mut self) -> Result<()> {
        self.client.command(":STOP")?;
        Ok(())
    }

    pub fn run(&mut self) -> Result<()> {
        self.client.command(":RUN")?;
        Ok(())
    }

    pub fn capture_waveform_raw(&mut self, channel: u8) -> Result<Vec<u8>> {
        self.client
            .command(&format!(":WAVeform:SOURce CHANnel{channel}"))?;
        self.client.command(":WAVeform:MODE NORMal")?;
        self.client.command(":WAVeform:FORMat BYTE")?;
        self.client.command(":WAVeform:STARt 1")?;

        let points_str = self.client.query_text(":WAVeform:POINts?")?;
        let points: u32 = points_str.trim().parse().unwrap_or(1000);
        self.client.command(&format!(":WAVeform:STOP {points}"))?;

        self.client
            .with_timeout(Duration::from_secs(10), |client| {
                client.query_binary_block(":WAVeform:DATA?")
            })
            .map_err(Into::into)
    }

    pub fn query_waveform_preamble(&mut self, channel: u8) -> Result<WaveformPreamble> {
        self.client
            .command(&format!(":WAVeform:SOURce CHANnel{channel}"))?;
        let resp = self.client.query_text(":WAVeform:PREamble?")?;
        parse_waveform_preamble(&resp)
    }

    pub fn scpi_mut(&mut self) -> &mut ScpiClient {
        &mut self.client
    }
}

fn parse_bool(raw: &str) -> Result<bool> {
    match raw.trim().to_uppercase().as_str() {
        "1" | "ON" => Ok(true),
        "0" | "OFF" => Ok(false),
        other => Err(RigolError::MalformedResponse(format!(
            "expected boolean, got '{other}'"
        ))),
    }
}

fn parse_f64(raw: &str) -> Result<f64> {
    raw.trim()
        .parse::<f64>()
        .map_err(|error| RigolError::MalformedResponse(format!("expected number: {error}")))
}

fn parse_u32(raw: &str) -> Result<u32> {
    raw.trim()
        .parse::<u32>()
        .map_err(|error| RigolError::MalformedResponse(format!("expected integer: {error}")))
}

pub fn parse_identity_response(resp: &str) -> Result<InstrumentIdentity> {
    let parts: Vec<&str> = resp.splitn(4, ',').collect();
    if parts.len() < 4 {
        return Err(RigolError::MalformedResponse(format!(
            "*IDN? returned {} fields, expected 4: '{resp}'",
            parts.len()
        )));
    }

    Ok(InstrumentIdentity {
        manufacturer: parts[0].trim().to_string(),
        model: parts[1].trim().to_string(),
        serial: parts[2].trim().to_string(),
        firmware: parts[3].trim().to_string(),
    })
}

pub fn parse_run_state_response(resp: &str) -> RunState {
    match resp.trim().to_uppercase().as_str() {
        "RUN" | "WAIT" | "TD" => RunState::Run,
        "STOP" => RunState::Stop,
        "SING" | "SINGLE" => RunState::Single,
        "AUTO" => RunState::Auto,
        other => RunState::Unknown(other.to_string()),
    }
}

pub fn parse_acquire_type_response(resp: &str) -> AcquireType {
    match resp.trim().to_uppercase().as_str() {
        "NORM" | "NORMAL" => AcquireType::Normal,
        "AVER" | "AVERAGE" | "AVERAGES" => AcquireType::Average,
        "PEAK" => AcquireType::Peak,
        "ULTRA" => AcquireType::Ultra,
        "HRES" | "HIGHRESOLUTION" => AcquireType::HighResolution,
        other => AcquireType::Unknown(other.to_string()),
    }
}

pub fn parse_waveform_preamble(resp: &str) -> Result<WaveformPreamble> {
    let parts: Vec<&str> = resp.split(',').collect();
    if parts.len() < 10 {
        return Err(RigolError::MalformedResponse(format!(
            "waveform preamble: expected 10 fields, got {}",
            parts.len()
        )));
    }

    Ok(WaveformPreamble {
        format: parse_u32(parts[0])?,
        wave_type: parse_u32(parts[1])?,
        points: parse_u32(parts[2])?,
        count: parse_u32(parts[3])?,
        x_increment: parse_f64(parts[4])?,
        x_origin: parse_f64(parts[5])?,
        x_reference: parse_f64(parts[6])?,
        y_increment: parse_f64(parts[7])?,
        y_origin: parse_f64(parts[8])?,
        y_reference: parse_f64(parts[9])?,
    })
}

#[cfg(test)]
mod tests {
    use super::{parse_acquire_type_response, parse_identity_response, parse_waveform_preamble};
    use crate::devices::rigol::model::AcquireType;

    #[test]
    fn parses_identity_response() {
        let id = parse_identity_response("RIGOL,DHO924S,DHO9S262702630,00.01.02").unwrap();
        assert_eq!(id.manufacturer, "RIGOL");
        assert_eq!(id.model, "DHO924S");
        assert_eq!(id.serial, "DHO9S262702630");
        assert_eq!(id.firmware, "00.01.02");
    }

    #[test]
    fn parses_acquire_type() {
        assert_eq!(parse_acquire_type_response("ULTRa"), AcquireType::Ultra);
    }

    #[test]
    fn parses_waveform_preamble() {
        let preamble = parse_waveform_preamble("0,2,1000,1,1.0e-9,0.0,0.0,0.01,0.0,127.0").unwrap();
        assert_eq!(preamble.points, 1000);
        assert!((preamble.y_increment - 0.01).abs() < f64::EPSILON);
    }
}
