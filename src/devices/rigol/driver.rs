//! Rigol DHO900-series device driver.
//!
//! This layer converts typed operations into SCPI commands and parses the
//! returned strings or binary blocks into Rust types used by the runtime and UI.

use std::time::Duration;

use thiserror::Error;

use crate::devices::rigol::model::{
    AcquireType, ChannelCoupling, InstrumentIdentity, MeasurementKind, MeasurementResult,
    RigolWaveform, RunState, TriggerSource, TriggerSweep, WaveformPreamble, build_waveform,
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

pub const MAX_PLOT_POINTS: usize = 1800;

/// Thin typed wrapper around a SCPI client for the supported Rigol feature set.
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

    pub fn set_timebase_scale(&mut self, value: f64) -> Result<()> {
        self.client.command(&format!(
            ":TIMebase:MAIN:SCALe {}",
            format_scpi_float(value)
        ))?;
        Ok(())
    }

    pub fn query_timebase_offset(&mut self) -> Result<f64> {
        parse_f64(&self.client.query_text(":TIMebase:MAIN:OFFSet?")?)
    }

    pub fn set_timebase_offset(&mut self, value: f64) -> Result<()> {
        self.client.command(&format!(
            ":TIMebase:MAIN:OFFSet {}",
            format_scpi_float(value)
        ))?;
        Ok(())
    }

    pub fn query_channel_enabled(&mut self, channel: u8) -> Result<bool> {
        parse_bool(
            &self
                .client
                .query_text(&format!(":CHANnel{channel}:DISPlay?"))?,
        )
    }

    pub fn set_channel_enabled(&mut self, channel: u8, enabled: bool) -> Result<()> {
        self.client.command(&format!(
            ":CHANnel{channel}:DISPlay {}",
            if enabled { "ON" } else { "OFF" }
        ))?;
        Ok(())
    }

    pub fn query_channel_scale(&mut self, channel: u8) -> Result<f64> {
        parse_f64(
            &self
                .client
                .query_text(&format!(":CHANnel{channel}:SCALe?"))?,
        )
    }

    pub fn set_channel_scale(&mut self, channel: u8, value: f64) -> Result<()> {
        self.client.command(&format!(
            ":CHANnel{channel}:SCALe {}",
            format_scpi_float(value)
        ))?;
        Ok(())
    }

    pub fn query_channel_offset(&mut self, channel: u8) -> Result<f64> {
        parse_f64(
            &self
                .client
                .query_text(&format!(":CHANnel{channel}:OFFSet?"))?,
        )
    }

    pub fn set_channel_offset(&mut self, channel: u8, value: f64) -> Result<()> {
        self.client.command(&format!(
            ":CHANnel{channel}:OFFSet {}",
            format_scpi_float(value)
        ))?;
        Ok(())
    }

    pub fn query_channel_coupling(&mut self, channel: u8) -> Result<ChannelCoupling> {
        Ok(parse_channel_coupling_response(
            &self
                .client
                .query_text(&format!(":CHANnel{channel}:COUPling?"))?,
        ))
    }

    pub fn set_channel_coupling(&mut self, channel: u8, coupling: ChannelCoupling) -> Result<()> {
        self.client.command(&format!(
            ":CHANnel{channel}:COUPling {}",
            channel_coupling_to_scpi(coupling)?
        ))?;
        Ok(())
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

    pub fn set_acquire_type(&mut self, acquire_type: AcquireType) -> Result<()> {
        self.client.command(&format!(
            ":ACQuire:TYPE {}",
            acquire_type_to_scpi(&acquire_type)?
        ))?;
        Ok(())
    }

    pub fn query_trigger_source(&mut self) -> Result<TriggerSource> {
        Ok(parse_trigger_source_response(
            &self.client.query_text(":TRIGger:EDGe:SOURce?")?,
        ))
    }

    pub fn set_trigger_source(&mut self, source: TriggerSource) -> Result<()> {
        self.client.command(&format!(
            ":TRIGger:EDGe:SOURce {}",
            trigger_source_to_scpi(&source)?
        ))?;
        Ok(())
    }

    pub fn query_trigger_level(&mut self) -> Result<f64> {
        parse_f64(&self.client.query_text(":TRIGger:EDGe:LEVel?")?)
    }

    pub fn set_trigger_level(&mut self, value: f64) -> Result<()> {
        self.client
            .command(&format!(":TRIGger:EDGe:LEVel {}", format_scpi_float(value)))?;
        Ok(())
    }

    pub fn query_trigger_sweep(&mut self) -> Result<TriggerSweep> {
        Ok(parse_trigger_sweep_response(
            &self.client.query_text(":TRIGger:SWEep?")?,
        ))
    }

    pub fn set_trigger_sweep(&mut self, sweep: TriggerSweep) -> Result<()> {
        self.client
            .command(&format!(":TRIGger:SWEep {}", trigger_sweep_to_scpi(sweep)?))?;
        Ok(())
    }

    pub fn query_measurement(
        &mut self,
        kind: MeasurementKind,
        channel: u8,
    ) -> Result<MeasurementResult> {
        let cmd = format!(":MEASure:ITEM? {},CHANnel{channel}", kind.scpi_name());
        Ok(MeasurementResult {
            kind,
            channel,
            value: parse_f64(&self.client.query_text(&cmd)?)?,
        })
    }

    pub fn capture_screenshot(&mut self) -> Result<Vec<u8>> {
        self.client
            .with_timeout(Duration::from_secs(20), |client| {
                client.query_binary_block(":DISPlay:DATA? PNG")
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

    pub fn single(&mut self) -> Result<()> {
        self.client.command(":SINGle")?;
        Ok(())
    }

    pub fn force_trigger(&mut self) -> Result<()> {
        self.client.command(":TFORce")?;
        Ok(())
    }

    pub fn autoset(&mut self) -> Result<()> {
        self.client.command(":AUToset")?;
        Ok(())
    }

    pub fn capture_waveform_raw(&mut self, channel: u8) -> Result<Vec<u8>> {
        self.client
            .command(&format!(":WAVeform:SOURce CHANnel{channel}"))?;
        self.client.command(":WAVeform:MODE NORMal")?;
        self.client.command(":WAVeform:FORMat BYTE")?;
        self.client.command(":WAVeform:STARt 1")?;

        // Ask the instrument how many points are currently available so the
        // follow-up binary transfer uses the active acquisition depth.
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

    pub fn capture_waveform(&mut self, channel: u8) -> Result<RigolWaveform> {
        let preamble = self.query_waveform_preamble(channel)?;
        let raw = self.capture_waveform_raw(channel)?;
        Ok(build_waveform(channel, &preamble, &raw, MAX_PLOT_POINTS))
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

fn format_scpi_float(value: f64) -> String {
    format!("{value:.12e}")
}

pub fn acquire_type_to_scpi(acquire_type: &AcquireType) -> Result<&'static str> {
    match acquire_type {
        AcquireType::Normal => Ok("NORMal"),
        AcquireType::Average => Ok("AVERages"),
        AcquireType::Peak => Ok("PEAK"),
        AcquireType::Ultra => Ok("ULTRa"),
        AcquireType::HighResolution | AcquireType::Unknown(_) => Err(
            RigolError::MalformedResponse("unsupported acquire type for set command".to_string()),
        ),
    }
}

pub fn channel_coupling_to_scpi(coupling: ChannelCoupling) -> Result<&'static str> {
    match coupling {
        ChannelCoupling::Dc => Ok("DC"),
        ChannelCoupling::Ac => Ok("AC"),
        ChannelCoupling::Gnd => Ok("GND"),
        ChannelCoupling::Unknown => Err(RigolError::MalformedResponse(
            "unsupported channel coupling for set command".to_string(),
        )),
    }
}

pub fn trigger_source_to_scpi(source: &TriggerSource) -> Result<String> {
    match source {
        TriggerSource::Channel(channel) if (1..=4).contains(channel) => {
            Ok(format!("CHANnel{channel}"))
        }
        TriggerSource::Ext => Ok("EXT".to_string()),
        TriggerSource::Channel(channel) => Err(RigolError::MalformedResponse(format!(
            "unsupported trigger source channel: {channel}"
        ))),
        TriggerSource::Unknown(raw) => Err(RigolError::MalformedResponse(format!(
            "unsupported trigger source for set command: {raw}"
        ))),
    }
}

pub fn trigger_sweep_to_scpi(sweep: TriggerSweep) -> Result<&'static str> {
    match sweep {
        TriggerSweep::Auto => Ok("AUTO"),
        TriggerSweep::Normal => Ok("NORMal"),
        TriggerSweep::Single => Ok("SINGle"),
        TriggerSweep::Unknown => Err(RigolError::MalformedResponse(
            "unsupported trigger sweep for set command".to_string(),
        )),
    }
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

pub fn parse_channel_coupling_response(resp: &str) -> ChannelCoupling {
    match resp.trim().to_uppercase().as_str() {
        "DC" => ChannelCoupling::Dc,
        "AC" => ChannelCoupling::Ac,
        "GND" => ChannelCoupling::Gnd,
        _ => ChannelCoupling::Unknown,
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

pub fn parse_trigger_source_response(resp: &str) -> TriggerSource {
    match resp.trim().to_uppercase().as_str() {
        "CHAN1" | "CHANNEL1" => TriggerSource::Channel(1),
        "CHAN2" | "CHANNEL2" => TriggerSource::Channel(2),
        "CHAN3" | "CHANNEL3" => TriggerSource::Channel(3),
        "CHAN4" | "CHANNEL4" => TriggerSource::Channel(4),
        "EXT" => TriggerSource::Ext,
        other => TriggerSource::Unknown(other.to_string()),
    }
}

pub fn parse_trigger_sweep_response(resp: &str) -> TriggerSweep {
    match resp.trim().to_uppercase().as_str() {
        "AUTO" => TriggerSweep::Auto,
        "NORM" | "NORMAL" => TriggerSweep::Normal,
        "SING" | "SINGLE" => TriggerSweep::Single,
        _ => TriggerSweep::Unknown,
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

    // The DHO preamble is a fixed-position CSV payload, so parsing by index is
    // clearer here than introducing an intermediate mapping type.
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
    use super::{
        MAX_PLOT_POINTS, acquire_type_to_scpi, channel_coupling_to_scpi,
        parse_acquire_type_response, parse_identity_response, parse_trigger_source_response,
        parse_trigger_sweep_response, parse_waveform_preamble, trigger_source_to_scpi,
        trigger_sweep_to_scpi,
    };
    use crate::devices::rigol::model::{AcquireType, ChannelCoupling, TriggerSource, TriggerSweep};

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
    fn parses_trigger_fields() {
        assert_eq!(
            parse_trigger_source_response("CHAN1"),
            TriggerSource::Channel(1)
        );
        assert_eq!(parse_trigger_sweep_response("NORM"), TriggerSweep::Normal);
    }

    #[test]
    fn parses_waveform_preamble() {
        let preamble = parse_waveform_preamble("0,2,1000,1,1.0e-9,0.0,0.0,0.01,0.0,127.0").unwrap();
        assert_eq!(preamble.points, 1000);
        assert!((preamble.y_increment - 0.01).abs() < f64::EPSILON);
    }

    #[test]
    fn maps_known_scpi_values() {
        assert_eq!(
            acquire_type_to_scpi(&AcquireType::Average).unwrap(),
            "AVERages"
        );
        assert_eq!(channel_coupling_to_scpi(ChannelCoupling::Ac).unwrap(), "AC");
        assert_eq!(
            trigger_source_to_scpi(&TriggerSource::Channel(3)).unwrap(),
            "CHANnel3"
        );
        assert_eq!(
            trigger_sweep_to_scpi(TriggerSweep::Single).unwrap(),
            "SINGle"
        );
    }

    #[test]
    fn plot_point_cap_is_reasonable() {
        assert!(MAX_PLOT_POINTS >= 1500);
        assert!(MAX_PLOT_POINTS <= 2000);
    }
}
