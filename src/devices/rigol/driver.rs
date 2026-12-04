//! Rigol DHO900-series device driver.
//!
//! This layer converts typed operations into SCPI commands and parses the
//! returned strings or binary blocks into Rust types used by the runtime and UI.
//!
//! **Connection model:** The DHO900 firmware supports multiple SCPI exchanges on
//! one connection only when write-only commands are interleaved between queries.
//! Back-to-back queries (no intervening command) cause the second query to time
//! out.  Waveform capture exploits the interleaved pattern; status snapshot reads
//! use one fresh connection per query.  See the runtime module docs for details.

use std::time::Duration;

use thiserror::Error;
use tracing::warn;

use crate::devices::rigol::model::{
    AcquireType, BandwidthLimit, ChannelCoupling, InstrumentIdentity, MeasurementKind,
    MeasurementResult, MemoryDepth, RigolWaveform, RunState, TriggerSlope, TriggerSource,
    TriggerSweep, WaveformPreamble, build_waveform, is_invalid_measurement_value,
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
    #[error("file I/O error: {0}")]
    FileIo(String),
    /// The instrument at the address is not of the DHO900 series.
    #[error("the instrument names itself '{0}', not a DHO900")]
    OtherModel(String),
}

pub type Result<T> = std::result::Result<T, RigolError>;

pub const MAX_PLOT_POINTS: usize = 1800;

/// Points in a NORMal-mode (screen) waveform read; the scope rejects a larger
/// `:WAVeform:STOP`.
const SCREEN_WAVEFORM_POINTS: u32 = 1000;

/// The longest screenshot the driver takes. The DHO900's screen has 1024 x 600 pixels (Rigol's
/// datasheet); as a PNG of three bytes a pixel that is at most about 1.8 MB, a bit more for the
/// PNG's own bytes, and 8 MiB leaves room for four bytes a pixel and more.
const MAX_SCREENSHOT_BYTES: usize = 8 * 1024 * 1024;

/// The longest waveform block the driver takes: the screen record, `SCREEN_WAVEFORM_POINTS`
/// points of one byte each (`:WAVeform:FORMat BYTE`), with room for 64 times as many.
const MAX_WAVEFORM_BYTES: usize = 64 * SCREEN_WAVEFORM_POINTS as usize;

/// Thin typed wrapper around a SCPI client for the supported Rigol feature set.
pub struct Dho900 {
    client: ScpiClient,
}

fn validate_channel(channel: u8) -> Result<()> {
    if !(1..=4).contains(&channel) {
        return Err(RigolError::MalformedResponse(format!(
            "channel must be 1..=4, got {channel}"
        )));
    }
    Ok(())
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
            format_scpi_float(value)?
        ))?;
        Ok(())
    }

    pub fn query_timebase_offset(&mut self) -> Result<f64> {
        parse_f64(&self.client.query_text(":TIMebase:MAIN:OFFSet?")?)
    }

    pub fn set_timebase_offset(&mut self, value: f64) -> Result<()> {
        self.client.command(&format!(
            ":TIMebase:MAIN:OFFSet {}",
            format_scpi_float(value)?
        ))?;
        Ok(())
    }

    pub fn query_channel_enabled(&mut self, channel: u8) -> Result<bool> {
        validate_channel(channel)?;
        parse_bool(
            &self
                .client
                .query_text(&format!(":CHANnel{channel}:DISPlay?"))?,
        )
    }

    pub fn set_channel_enabled(&mut self, channel: u8, enabled: bool) -> Result<()> {
        validate_channel(channel)?;
        self.client.command(&format!(
            ":CHANnel{channel}:DISPlay {}",
            if enabled { "ON" } else { "OFF" }
        ))?;
        Ok(())
    }

    pub fn query_channel_scale(&mut self, channel: u8) -> Result<f64> {
        validate_channel(channel)?;
        parse_f64(
            &self
                .client
                .query_text(&format!(":CHANnel{channel}:SCALe?"))?,
        )
    }

    pub fn set_channel_scale(&mut self, channel: u8, value: f64) -> Result<()> {
        validate_channel(channel)?;
        self.client.command(&format!(
            ":CHANnel{channel}:SCALe {}",
            format_scpi_float(value)?
        ))?;
        Ok(())
    }

    pub fn query_channel_offset(&mut self, channel: u8) -> Result<f64> {
        validate_channel(channel)?;
        parse_f64(
            &self
                .client
                .query_text(&format!(":CHANnel{channel}:OFFSet?"))?,
        )
    }

    pub fn set_channel_offset(&mut self, channel: u8, value: f64) -> Result<()> {
        validate_channel(channel)?;
        self.client.command(&format!(
            ":CHANnel{channel}:OFFSet {}",
            format_scpi_float(value)?
        ))?;
        Ok(())
    }

    pub fn query_channel_coupling(&mut self, channel: u8) -> Result<ChannelCoupling> {
        validate_channel(channel)?;
        Ok(parse_channel_coupling_response(
            &self
                .client
                .query_text(&format!(":CHANnel{channel}:COUPling?"))?,
        ))
    }

    pub fn set_channel_coupling(&mut self, channel: u8, coupling: ChannelCoupling) -> Result<()> {
        validate_channel(channel)?;
        self.client.command(&format!(
            ":CHANnel{channel}:COUPling {}",
            channel_coupling_to_scpi(coupling)?
        ))?;
        Ok(())
    }

    pub fn query_channel_probe(&mut self, channel: u8) -> Result<f64> {
        validate_channel(channel)?;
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
        self.client.command(&format!(
            ":TRIGger:EDGe:LEVel {}",
            format_scpi_float(value)?
        ))?;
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

    pub fn query_trigger_slope(&mut self) -> Result<TriggerSlope> {
        Ok(parse_trigger_slope_response(
            &self.client.query_text(":TRIGger:EDGe:SLOPe?")?,
        ))
    }

    pub fn set_trigger_slope(&mut self, slope: TriggerSlope) -> Result<()> {
        self.client.command(&format!(
            ":TRIGger:EDGe:SLOPe {}",
            trigger_slope_to_scpi(slope)?
        ))?;
        Ok(())
    }

    pub fn query_channel_bandwidth_limit(&mut self, channel: u8) -> Result<BandwidthLimit> {
        validate_channel(channel)?;
        Ok(parse_bandwidth_limit_response(
            &self
                .client
                .query_text(&format!(":CHANnel{channel}:BWLimit?"))?,
        ))
    }

    pub fn set_channel_bandwidth_limit(
        &mut self,
        channel: u8,
        limit: BandwidthLimit,
    ) -> Result<()> {
        validate_channel(channel)?;
        self.client.command(&format!(
            ":CHANnel{channel}:BWLimit {}",
            bandwidth_limit_to_scpi(limit)?
        ))?;
        Ok(())
    }

    pub fn query_channel_inverted(&mut self, channel: u8) -> Result<bool> {
        validate_channel(channel)?;
        parse_bool(
            &self
                .client
                .query_text(&format!(":CHANnel{channel}:INVert?"))?,
        )
    }

    pub fn set_channel_inverted(&mut self, channel: u8, inverted: bool) -> Result<()> {
        validate_channel(channel)?;
        self.client.command(&format!(
            ":CHANnel{channel}:INVert {}",
            if inverted { "ON" } else { "OFF" }
        ))?;
        Ok(())
    }

    pub fn query_memory_depth(&mut self) -> Result<MemoryDepth> {
        Ok(parse_memory_depth_response(
            &self.client.query_text(":ACQuire:MDEPth?")?,
        ))
    }

    pub fn set_memory_depth(&mut self, depth: MemoryDepth) -> Result<()> {
        self.client
            .command(&format!(":ACQuire:MDEPth {}", memory_depth_to_scpi(depth)?))?;
        Ok(())
    }

    pub fn query_sample_rate(&mut self) -> Result<f64> {
        parse_f64(&self.client.query_text(":ACQuire:SRATe?")?)
    }

    pub fn query_averages(&mut self) -> Result<u32> {
        parse_u32(&self.client.query_text(":ACQuire:AVERages?")?)
    }

    pub fn set_averages(&mut self, count: u32) -> Result<()> {
        if !(2..=65536).contains(&count) || !count.is_power_of_two() {
            return Err(RigolError::MalformedResponse(format!(
                "averages must be a power of 2 in 2..=65536, got {count}"
            )));
        }
        self.client.command(&format!(":ACQuire:AVERages {count}"))?;
        Ok(())
    }

    pub fn query_measurement(
        &mut self,
        kind: MeasurementKind,
        channel: u8,
    ) -> Result<MeasurementResult> {
        validate_channel(channel)?;
        let cmd = format!(":MEASure:ITEM? {},CHANnel{channel}", kind.scpi_name());
        let value = parse_f64(&self.client.query_text(&cmd)?)?;
        // The scope's "no value" marker stays as sent, so it still shows as "--".
        let value = if kind.is_answered_as_ratio() && !is_invalid_measurement_value(value) {
            value * 100.0
        } else {
            value
        };
        Ok(MeasurementResult {
            kind,
            channel,
            value,
        })
    }

    pub fn capture_screenshot(&mut self) -> Result<Vec<u8>> {
        self.client
            .with_timeout(Duration::from_secs(20), |client| {
                client.query_binary_block(":DISPlay:DATA? PNG", MAX_SCREENSHOT_BYTES)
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
        validate_channel(channel)?;
        self.client
            .command(&format!(":WAVeform:SOURce CHANnel{channel}"))?;
        self.client.command(":WAVeform:MODE NORMal")?;
        self.client.command(":WAVeform:FORMat BYTE")?;
        self.client.command(":WAVeform:STARt 1")?;
        // POINts? only echoes STOP - STARt + 1, so it cannot be used to size
        // the read: a stale STOP would be written back forever. Always request
        // the whole screen record.
        self.client
            .command(&format!(":WAVeform:STOP {SCREEN_WAVEFORM_POINTS}"))?;

        self.client
            .with_timeout(Duration::from_secs(10), |client| {
                client.query_binary_block(":WAVeform:DATA?", MAX_WAVEFORM_BYTES)
            })
            .map_err(Into::into)
    }

    pub fn query_waveform_preamble(&mut self, channel: u8) -> Result<WaveformPreamble> {
        validate_channel(channel)?;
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

fn format_scpi_float(value: f64) -> Result<String> {
    if !value.is_finite() {
        return Err(RigolError::MalformedResponse(format!(
            "cannot send non-finite value {value} to instrument"
        )));
    }
    Ok(format!("{value:.12e}"))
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

/// Maker, model, serial number and firmware, at the first three commas of the `*IDN?` reply. The
/// model has to start with `DHO9`, the DHO900 series, so that the scope's commands go to no other
/// instrument.
pub fn parse_identity_response(resp: &str) -> Result<InstrumentIdentity> {
    let parts: Vec<&str> = resp.splitn(4, ',').collect();
    if parts.len() < 4 {
        return Err(RigolError::MalformedResponse(format!(
            "*IDN? returned {} fields, expected 4: '{resp}'",
            parts.len()
        )));
    }
    let model = parts[1].trim();
    if !model.starts_with("DHO9") {
        return Err(RigolError::OtherModel(model.to_string()));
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
        other => {
            warn!("unknown channel coupling response: '{other}'");
            ChannelCoupling::Unknown
        }
    }
}

pub fn parse_acquire_type_response(resp: &str) -> AcquireType {
    match resp.trim().to_uppercase().as_str() {
        "NORM" | "NORMAL" => AcquireType::Normal,
        "AVER" | "AVERAGE" | "AVERAGES" => AcquireType::Average,
        "PEAK" => AcquireType::Peak,
        "ULTR" | "ULTRA" => AcquireType::Ultra,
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
        other => {
            warn!("unknown trigger sweep response: '{other}'");
            TriggerSweep::Unknown
        }
    }
}

pub fn parse_trigger_slope_response(resp: &str) -> TriggerSlope {
    match resp.trim().to_uppercase().as_str() {
        "POS" | "POSITIVE" => TriggerSlope::Rising,
        "NEG" | "NEGATIVE" => TriggerSlope::Falling,
        "RFAL" | "RFALL" => TriggerSlope::Either,
        other => {
            warn!("unknown trigger slope response: '{other}'");
            TriggerSlope::Unknown
        }
    }
}

pub fn trigger_slope_to_scpi(slope: TriggerSlope) -> Result<&'static str> {
    match slope {
        TriggerSlope::Rising => Ok("POSitive"),
        TriggerSlope::Falling => Ok("NEGative"),
        TriggerSlope::Either => Ok("RFALl"),
        TriggerSlope::Unknown => Err(RigolError::MalformedResponse(
            "unsupported trigger slope for set command".to_string(),
        )),
    }
}

pub fn parse_bandwidth_limit_response(resp: &str) -> BandwidthLimit {
    match resp.trim().to_uppercase().as_str() {
        "OFF" | "0" => BandwidthLimit::Off,
        "20M" => BandwidthLimit::Mhz20,
        other => {
            warn!("unknown bandwidth limit response: '{other}'");
            BandwidthLimit::Unknown
        }
    }
}

pub fn bandwidth_limit_to_scpi(limit: BandwidthLimit) -> Result<&'static str> {
    match limit {
        BandwidthLimit::Off => Ok("OFF"),
        BandwidthLimit::Mhz20 => Ok("20M"),
        BandwidthLimit::Unknown => Err(RigolError::MalformedResponse(
            "unsupported bandwidth limit for set command".to_string(),
        )),
    }
}

pub fn parse_memory_depth_response(resp: &str) -> MemoryDepth {
    let trimmed = resp.trim().to_uppercase();
    if trimmed == "AUTO" {
        return MemoryDepth::Auto;
    }
    // The instrument returns memory depth in scientific notation (e.g. "1.000E+6").
    if let Ok(value) = trimmed.parse::<f64>() {
        let rounded = value.round() as u64;
        match rounded {
            1_000 => MemoryDepth::K1,
            10_000 => MemoryDepth::K10,
            100_000 => MemoryDepth::K100,
            1_000_000 => MemoryDepth::M1,
            10_000_000 => MemoryDepth::M10,
            25_000_000 => MemoryDepth::M25,
            50_000_000 => MemoryDepth::M50,
            _ => MemoryDepth::Unknown,
        }
    } else {
        MemoryDepth::Unknown
    }
}

pub fn memory_depth_to_scpi(depth: MemoryDepth) -> Result<&'static str> {
    match depth {
        MemoryDepth::Auto => Ok("AUTO"),
        MemoryDepth::K1 => Ok("1000"),
        MemoryDepth::K10 => Ok("10000"),
        MemoryDepth::K100 => Ok("100000"),
        MemoryDepth::M1 => Ok("1000000"),
        MemoryDepth::M10 => Ok("10000000"),
        MemoryDepth::M25 => Ok("25000000"),
        MemoryDepth::M50 => Ok("50000000"),
        MemoryDepth::Unknown => Err(RigolError::MalformedResponse(
            "unsupported memory depth for set command".to_string(),
        )),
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
    use std::io::{BufRead, BufReader, Write};
    use std::net::TcpListener;
    use std::thread;
    use std::time::Duration;

    use super::{
        Dho900, MAX_PLOT_POINTS, MAX_SCREENSHOT_BYTES, MAX_WAVEFORM_BYTES, RigolError,
        acquire_type_to_scpi, channel_coupling_to_scpi, parse_acquire_type_response,
        parse_identity_response, parse_memory_depth_response, parse_run_state_response,
        parse_trigger_source_response, parse_trigger_sweep_response, parse_waveform_preamble,
        trigger_source_to_scpi, trigger_sweep_to_scpi,
    };
    use crate::devices::rigol::model::{
        AcquireType, ChannelCoupling, MeasurementKind, MemoryDepth, RunState, TriggerSource,
        TriggerSweep, format_measurement_value,
    };
    use crate::protocol::scpi::ScpiClient;
    use crate::transport::tcp::TcpConnection;

    #[test]
    fn parses_identity_response() {
        let id = parse_identity_response("RIGOL,DHO924S,DHO9S254400123,00.01.02").unwrap();
        assert_eq!(id.manufacturer, "RIGOL");
        assert_eq!(id.model, "DHO924S");
        assert_eq!(id.serial, "DHO9S254400123");
        assert_eq!(id.firmware, "00.01.02");
    }

    #[test]
    fn an_identity_of_another_model_is_an_error_that_names_it() {
        let other =
            parse_identity_response("Rigol Technologies,DM858,DM8A000000000,00.01.00.00.22");
        assert!(
            matches!(&other, Err(RigolError::OtherModel(model)) if model == "DM858"),
            "{other:?}"
        );
        assert!(other.unwrap_err().to_string().contains("DM858"));
        // Every model of the DHO900 series is taken in.
        assert!(
            parse_identity_response("RIGOL TECHNOLOGIES,DHO914,DHO9A000000000,00.01.04").is_ok()
        );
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
        const { assert!(MAX_PLOT_POINTS >= 1500) };
        const { assert!(MAX_PLOT_POINTS <= 2000) };
    }

    #[test]
    fn parses_acquire_type_ultr() {
        assert_eq!(parse_acquire_type_response("ULTR"), AcquireType::Ultra);
        assert_eq!(parse_acquire_type_response("ULTRa"), AcquireType::Ultra);
        assert_eq!(parse_acquire_type_response("NORM"), AcquireType::Normal);
        assert_eq!(parse_acquire_type_response("AVER"), AcquireType::Average);
        assert_eq!(parse_acquire_type_response("PEAK"), AcquireType::Peak);
        assert_eq!(
            parse_acquire_type_response("HRES"),
            AcquireType::HighResolution
        );
    }

    #[test]
    fn parses_run_state_all_variants() {
        assert_eq!(parse_run_state_response("RUN"), RunState::Run);
        assert_eq!(parse_run_state_response("TD"), RunState::Run);
        assert_eq!(parse_run_state_response("WAIT"), RunState::Run);
        assert_eq!(parse_run_state_response("AUTO"), RunState::Auto);
        assert_eq!(parse_run_state_response("STOP"), RunState::Stop);
        assert_eq!(parse_run_state_response("SING"), RunState::Single);
        assert_eq!(parse_run_state_response("SINGLE"), RunState::Single);
    }

    /// Serves one connection: each line gets the reply `reply` gives it, a line without one
    /// gets none. Its thread ends when the client closes the connection or after 10 s without
    /// a line.
    fn spawn_fake_scope_replying(reply: fn(&str) -> Option<&'static str>) -> u16 {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        thread::spawn(move || {
            let (stream, _) = listener.accept().unwrap();
            stream
                .set_read_timeout(Some(Duration::from_secs(10)))
                .unwrap();
            let mut writer = stream.try_clone().unwrap();
            for line in BufReader::new(stream).lines() {
                let Ok(line) = line else {
                    break;
                };
                if let Some(text) = reply(&line) {
                    writeln!(writer, "{text}").unwrap();
                }
            }
        });
        port
    }

    fn scope_on(port: u16) -> Dho900 {
        let conn = TcpConnection::connect("127.0.0.1", port, Duration::from_secs(2)).unwrap();
        Dho900::new(ScpiClient::new(conn))
    }

    // The replies below are written for these tests: the form of the scope's reply was not
    // captured, and they come from no document. The factor 100 was compared at the scope
    // against its Result panel on 2026-11-19 (docs/devices/rigol-dho924s.md).

    #[test]
    fn duty_overshoot_and_preshoot_are_read_as_a_ratio_and_kept_in_percent() {
        let port = spawn_fake_scope_replying(|line| match line {
            ":MEASure:ITEM? PDUTy,CHANnel1" => Some("5.000000E-01"),
            ":MEASure:ITEM? NDUTy,CHANnel1" => Some("5.000000E-01"),
            ":MEASure:ITEM? OVERshoot,CHANnel1" => Some("1.200000E-02"),
            ":MEASure:ITEM? PREShoot,CHANnel1" => Some("1.000000E-02"),
            _ => None,
        });
        let mut scope = scope_on(port);
        for (kind, percent) in [
            (MeasurementKind::DutyCycle, 50.0),
            (MeasurementKind::NegativeDuty, 50.0),
            (MeasurementKind::Overshoot, 1.2),
            (MeasurementKind::Preshoot, 1.0),
        ] {
            let value = scope.query_measurement(kind, 1).unwrap().value;
            assert!((value - percent).abs() < 1e-9, "{kind}: {value}");
        }
    }

    #[test]
    fn other_measurements_are_kept_as_the_scope_sends_them() {
        let port = spawn_fake_scope_replying(|line| match line {
            ":MEASure:ITEM? VPP,CHANnel1" => Some("3.036800E+00"),
            ":MEASure:ITEM? FREQuency,CHANnel1" => Some("1.000000E+03"),
            _ => None,
        });
        let mut scope = scope_on(port);
        for (kind, sent) in [
            (MeasurementKind::Vpp, 3.0368),
            (MeasurementKind::Frequency, 1000.0),
        ] {
            let value = scope.query_measurement(kind, 1).unwrap().value;
            assert!((value - sent).abs() < 1e-9, "{kind}: {value}");
        }
    }

    #[test]
    fn a_duty_the_scope_marks_as_invalid_still_shows_as_no_value() {
        let port = spawn_fake_scope_replying(|line| match line {
            ":MEASure:ITEM? PDUTy,CHANnel1" => Some("9.9E37"),
            _ => None,
        });
        let mut scope = scope_on(port);
        let value = scope
            .query_measurement(MeasurementKind::DutyCycle, 1)
            .unwrap()
            .value;
        assert_eq!(value, 9.9e37);
        assert_eq!(
            format_measurement_value(MeasurementKind::DutyCycle, value),
            "--"
        );
    }

    /// Serves one connection like a DHO924S in NORMal waveform mode: STOP
    /// starts stale at 12, POINts? echoes STOP - STARt + 1, and a STOP past
    /// the 1000-point screen record is rejected, keeping the old value.
    fn spawn_fake_scope_with_stale_stop() -> u16 {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        thread::spawn(move || {
            let (stream, _) = listener.accept().unwrap();
            let mut writer = stream.try_clone().unwrap();
            let (mut start, mut stop) = (1_usize, 12_usize);
            for line in BufReader::new(stream).lines() {
                let line = line.unwrap();
                let (cmd, arg) = line.split_once(' ').unwrap_or((line.as_str(), ""));
                match cmd {
                    ":WAVeform:STARt" => start = arg.parse().unwrap(),
                    ":WAVeform:STOP" => {
                        let requested: usize = arg.parse().unwrap();
                        if requested <= 1000 {
                            stop = requested;
                        }
                    }
                    ":WAVeform:POINts?" => writeln!(writer, "{}", stop - start + 1).unwrap(),
                    ":WAVeform:PREamble?" => writeln!(
                        writer,
                        "0,0,{},1,5.000000E-4,-5.000000E-1,0.000000,3.4133E-03,0,128",
                        stop - start + 1
                    )
                    .unwrap(),
                    ":WAVeform:DATA?" => {
                        let len = stop - start + 1;
                        write!(writer, "#9{len:09}").unwrap();
                        writer.write_all(&vec![128; len]).unwrap();
                        writer.write_all(b"\n").unwrap();
                    }
                    _ => {}
                }
            }
        });
        port
    }

    #[test]
    fn waveform_capture_reads_the_full_screen_despite_stale_stop() {
        let port = spawn_fake_scope_with_stale_stop();
        let conn = TcpConnection::connect("127.0.0.1", port, Duration::from_secs(2)).unwrap();
        let mut scope = Dho900::new(ScpiClient::new(conn));

        let waveform = scope.capture_waveform(1).unwrap();

        assert_eq!(waveform.sample_count, 1000);
        let (start, end) = waveform.time_range().unwrap();
        assert!((start - -0.5).abs() < 1e-9);
        assert!((end - -0.0005).abs() < 1e-9);
    }

    #[test]
    fn a_screenshot_or_a_waveform_longer_than_its_cap_is_an_error() {
        // Each block query gets only the header of a block one byte longer than its cap.
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let fake = thread::spawn(move || {
            for _ in 0..2 {
                let (stream, _) = listener.accept().unwrap();
                // No read waits for ever, also when the client under test changes.
                stream
                    .set_read_timeout(Some(Duration::from_secs(10)))
                    .unwrap();
                let mut writer = stream.try_clone().unwrap();
                for line in BufReader::new(stream).lines() {
                    let Ok(line) = line else {
                        break;
                    };
                    let length = match line.as_str() {
                        ":DISPlay:DATA? PNG" => MAX_SCREENSHOT_BYTES + 1,
                        ":WAVeform:DATA?" => MAX_WAVEFORM_BYTES + 1,
                        _ => continue,
                    };
                    write!(writer, "#9{length:09}").unwrap();
                }
            }
        });
        let connect = || {
            let conn = TcpConnection::connect("127.0.0.1", port, Duration::from_secs(5)).unwrap();
            Dho900::new(ScpiClient::new(conn))
        };
        let screenshot = connect().capture_screenshot();
        assert!(
            matches!(&screenshot, Err(error) if error.to_string().contains(&format!("{}", MAX_SCREENSHOT_BYTES + 1))),
            "{screenshot:?}"
        );
        let waveform = connect().capture_waveform_raw(1);
        assert!(
            matches!(&waveform, Err(error) if error.to_string().contains(&format!("{}", MAX_WAVEFORM_BYTES + 1))),
            "{waveform:?}"
        );
        fake.join().unwrap();
    }

    #[test]
    fn parses_memory_depth_scientific_notation() {
        assert_eq!(parse_memory_depth_response("AUTO"), MemoryDepth::Auto);
        assert_eq!(parse_memory_depth_response("1.000E+3"), MemoryDepth::K1);
        assert_eq!(parse_memory_depth_response("1.000E+4"), MemoryDepth::K10);
        assert_eq!(parse_memory_depth_response("1.000E+5"), MemoryDepth::K100);
        assert_eq!(parse_memory_depth_response("1.000E+6"), MemoryDepth::M1);
        assert_eq!(parse_memory_depth_response("1.000E+7"), MemoryDepth::M10);
        assert_eq!(parse_memory_depth_response("2.500E+7"), MemoryDepth::M25);
        assert_eq!(parse_memory_depth_response("5.000E+7"), MemoryDepth::M50);
        assert_eq!(
            parse_memory_depth_response("9.999E+9"),
            MemoryDepth::Unknown
        );
    }
}
