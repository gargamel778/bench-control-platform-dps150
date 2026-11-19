//! The DM858's operations over SCPI on its TCP socket: the twelve queries the app sends on its
//! own, the parsers of their replies, the lines of the typed writes a page sends, and the lines
//! of the console with the proof after each that the replies are in step.

use std::time::{Duration, Instant};

use thiserror::Error;

use super::model::{Config, Function, Identity, Reading, Setup, Write, console_refusal};
use crate::protocol::scpi::{ScpiClient, ScpiError};
use crate::transport::tcp::{TcpConnection, TcpError};

/// Every text the app sends the multimeter on its own: each one a query that only reads. `query`
/// refuses any other text in every build, and the tests pin the list. A typed write, sent only
/// on a click on the page, is one of the lines of `line`.
pub const QUERIES: [&str; 12] = [
    "*IDN?",
    "DATA:LAST?",
    "CONFigure?",
    "VOLTage:DC:RANGe:AUTO?",
    "VOLTage:AC:RANGe:AUTO?",
    "CURRent:DC:RANGe:AUTO?",
    "CURRent:AC:RANGe:AUTO?",
    "RESistance:RANGe:AUTO?",
    "CAPacitance:RANGe:AUTO?",
    "VOLTage:DC:NPLC?",
    "CURRent:DC:NPLC?",
    "RESistance:NPLC?",
];

/// What went wrong with a query.
#[derive(Debug, Error)]
pub enum Error {
    /// The connection, the deadline or the transfer failed.
    #[error(transparent)]
    Scpi(#[from] ScpiError),
    /// The multimeter answered something the driver does not read.
    #[error("unexpected reply to {query}: '{reply}'")]
    Reply { query: &'static str, reply: String },
    /// The instrument at the address is not a DM858.
    #[error("the instrument names itself '{0}', not a DM858")]
    OtherModel(String),
    /// The reply has the form of another query's reply: a reply came after its deadline and
    /// the client's short wait, and every reply since is one behind. Only a new connection
    /// brings the replies back in step.
    #[error(
        "the multimeter's replies are out of step: {query} got '{reply}', the reply to another \
         query; connect again"
    )]
    OutOfStep { query: &'static str, reply: String },
    /// A typed write that has no line: the function has no such node or rate, or the range was
    /// not measured at the bench. Nothing was sent.
    #[error("the function has no such setting")]
    NoCommand,
    /// After Remote, the new connection reached another instrument than the one connected
    /// before; the worker keeps no connection to it.
    #[error("the instrument that answered after Remote is not the multimeter that was connected")]
    NotTheSame,
    /// A console line the console does not send, with the reason; nothing was sent.
    #[error("{0}")]
    Refused(&'static str),
    /// After a console line, `*IDN?` got no reply of the connected multimeter within the
    /// timeout: a reply of the line may still come and be read as a poll's.
    #[error(
        "the multimeter did not answer *IDN? as itself after the console's line, so its replies \
         may be out of step; connect again"
    )]
    Unproven,
}

/// The line of `write`: `FUNCtion "<name>"`, `<node>:RANGe:AUTO ON`, `<node>:RANGe <range>` or
/// `<node>:NPLC <cycles>`, each number as Rust writes the value of the model's table, without an
/// exponent. None where the function has no node or no rate, and for a range that is not one of
/// its `ranges`, so that no range leaves that was not measured at the bench.
pub fn line(write: Write) -> Option<String> {
    match write {
        Write::Function(function) => Some(format!("FUNCtion \"{}\"", function.scpi_name())),
        Write::AutoRange(function) => Some(format!("{}:RANGe:AUTO ON", function.node()?)),
        Write::Range(function, range) => {
            let node = function.node()?;
            let mut ranges = function.ranges().into_iter();
            let range = ranges.find(|of| (range - of).abs() <= of * 1e-6)?;
            Some(format!("{node}:RANGe {range}"))
        }
        Write::Rate(function, rate) => {
            let node = function.node().filter(|_| function.has_rate())?;
            Some(format!("{node}:NPLC {}", rate.nplc()))
        }
    }
}

/// A function the driver reads the setup of: the first word of its `CONFigure?` reply, and the
/// queries of its range switch and of its rate, where it has them.
struct Row {
    word: &'static str,
    function: Function,
    auto_range: Option<&'static str>,
    nplc: Option<&'static str>,
}

/// The functions whose setup the multimeter answered at the bench. Continuity and frequency have
/// neither a range nor a rate; the AC functions and capacitance have no rate.
const ROWS: [Row; 8] = [
    Row {
        word: "VOLT",
        function: Function::DcVoltage,
        auto_range: Some("VOLTage:DC:RANGe:AUTO?"),
        nplc: Some("VOLTage:DC:NPLC?"),
    },
    Row {
        word: "VOLT:AC",
        function: Function::AcVoltage,
        auto_range: Some("VOLTage:AC:RANGe:AUTO?"),
        nplc: None,
    },
    Row {
        word: "CURR",
        function: Function::DcCurrent,
        auto_range: Some("CURRent:DC:RANGe:AUTO?"),
        nplc: Some("CURRent:DC:NPLC?"),
    },
    Row {
        word: "CURR:AC",
        function: Function::AcCurrent,
        auto_range: Some("CURRent:AC:RANGe:AUTO?"),
        nplc: None,
    },
    Row {
        word: "RES",
        function: Function::Resistance,
        auto_range: Some("RESistance:RANGe:AUTO?"),
        nplc: Some("RESistance:NPLC?"),
    },
    Row {
        word: "CONT",
        function: Function::Continuity,
        auto_range: None,
        nplc: None,
    },
    Row {
        word: "CAP",
        function: Function::Capacitance,
        auto_range: Some("CAPacitance:RANGe:AUTO?"),
        nplc: None,
    },
    Row {
        word: "FREQ",
        function: Function::Frequency,
        auto_range: None,
        nplc: None,
    },
];

/// A `CONFigure?` reply as the driver reads it: the function's word and the numbers after it,
/// such as `VOLT` and 0.1 and 1E-06. Two polls compare it to see whether the setup moved.
#[derive(Debug, Clone, PartialEq)]
pub struct Configuration {
    word: String,
    numbers: Vec<f64>,
}

impl Configuration {
    /// The row of its function; none for a function whose setup the driver does not read.
    fn row(&self) -> Option<&'static Row> {
        ROWS.iter().find(|row| row.word == self.word)
    }

    /// Its function; none for a function whose setup the driver does not read.
    fn function(&self) -> Option<Function> {
        self.row().map(|row| row.function)
    }

    /// The range in the function's base unit: the first number, in the functions that have one,
    /// those with a range switch.
    fn range(&self) -> Option<f64> {
        let row = self.row()?;
        row.auto_range.and(self.numbers.first().copied())
    }
}

/// A DM858 on one open connection. While the connection is open, the multimeter locks its keys.
pub struct RigolDm858 {
    client: ScpiClient,
    /// The reply deadline of its `Config`, which also bounds the proof after a console line.
    timeout: Duration,
}

impl RigolDm858 {
    /// Opens the connection to the multimeter that `config` names; sends nothing.
    pub fn connect(config: &Config) -> Result<Self, Error> {
        let connection = TcpConnection::connect(&config.host, config.port, config.timeout())
            .map_err(ScpiError::from)?;
        Ok(Self {
            client: ScpiClient::new(connection),
            timeout: config.timeout(),
        })
    }

    /// What the multimeter says of itself; an instrument of another model is an error.
    pub fn identify(&mut self) -> Result<Identity, Error> {
        parse_identity(&self.query("*IDN?")?)
    }

    /// The last reading, taken `t` seconds after the connection opened, with the setup it was
    /// taken on: `CONFigure?`, `DATA:LAST?` and `CONFigure?` again. Gives the second
    /// `CONFigure?` reply, and the reading unless the two replies differ or name another known
    /// function than its token (`taken`): the range or the function can move between the
    /// queries. Where the word or the token is unknown, the reading comes without a range.
    pub fn read(&mut self, t: f64) -> Result<(Configuration, Option<Reading>), Error> {
        let before = self.configuration()?;
        let reply = self.query("DATA:LAST?")?;
        let reading = in_step("DATA:LAST?", &reply, parse_reading(&reply, t))?;
        let after = self.configuration()?;
        let reading = taken(&before, reading, &after);
        Ok((after, reading))
    }

    /// The setup of `configuration`, a reply of `read`: the function, its range, whether the
    /// range is on auto and the rate, as set at the multimeter. Sends the queries of its range
    /// switch and its rate, where it has them; `None` for a function whose setup the driver does
    /// not read, which then sends nothing.
    pub fn setup(&mut self, configuration: &Configuration) -> Result<Option<Setup>, Error> {
        let Some(row) = configuration.row() else {
            return Ok(None);
        };
        let auto_range = match row.auto_range {
            Some(query) => {
                let reply = self.query(query)?;
                Some(in_step(query, &reply, parse_switch(query, &reply))?)
            }
            None => None,
        };
        let nplc = match row.nplc {
            Some(query) => {
                let reply = self.query(query)?;
                Some(in_step(query, &reply, parse_number(query, &reply))?)
            }
            None => None,
        };
        Ok(Some(Setup {
            function: row.function,
            range: configuration.range(),
            auto_range,
            nplc,
        }))
    }

    /// Sends the line of `write`, which gets no reply; `Error::NoCommand`, and nothing sent,
    /// where it has none.
    pub fn write(&mut self, write: Write) -> Result<(), Error> {
        let line = line(write).ok_or(Error::NoCommand)?;
        Ok(self.client.command(&line)?)
    }

    /// The setup as set at the multimeter: the `CONFigure?` reply and `setup` of it.
    pub fn read_setup(&mut self) -> Result<(Configuration, Option<Setup>), Error> {
        let configuration = self.configuration()?;
        let setup = self.setup(&configuration)?;
        Ok((configuration, setup))
    }

    /// Sends a console line as a command, which gets no reply; `Error::Refused`, and nothing
    /// sent, for a line the console refuses as a command.
    pub fn send(&mut self, line: &str) -> Result<(), Error> {
        if let Some(text) = console_refusal(line, true) {
            return Err(Error::Refused(text));
        }
        Ok(self.client.command(line)?)
    }

    /// Sends a console line as a query and reads one line of reply; `None` without a reply within
    /// the timeout. `Error::Refused`, and nothing sent, for a line the console refuses.
    pub fn ask(&mut self, line: &str) -> Result<Option<String>, Error> {
        if let Some(text) = console_refusal(line, false) {
            return Err(Error::Refused(text));
        }
        match self.client.query_text(line) {
            Ok(reply) => Ok(Some(reply)),
            Err(ScpiError::Transport(TcpError::Timeout(_))) => Ok(None),
            Err(error) => Err(error.into()),
        }
    }

    /// The proof after a console line that the replies are in step: asks `*IDN?` and reads lines
    /// until one is `identity`, the connected multimeter's, within the timeout counted from the
    /// query; then drops what arrives within the client's short wait. Gives the lines before the
    /// identity, late replies of the console's line. `Error::Unproven` without the identity in
    /// time.
    pub fn prove_in_step(&mut self, identity: &Identity) -> Result<Vec<String>, Error> {
        let asked = Instant::now();
        let mut late = Vec::new();
        let mut line = self.query("*IDN?");
        loop {
            match line {
                Ok(text) if parse_identity(&text).is_ok_and(|found| found == *identity) => {
                    self.client.drain()?;
                    return Ok(late);
                }
                Ok(text) => late.push(text),
                Err(Error::Scpi(ScpiError::Transport(TcpError::Timeout(_)))) => {
                    return Err(Error::Unproven);
                }
                Err(error) => return Err(error),
            }
            let left = self.timeout.saturating_sub(asked.elapsed());
            if left.is_zero() {
                return Err(Error::Unproven);
            }
            line = self
                .client
                .with_timeout(left, ScpiClient::read_line)
                .map_err(Error::from);
        }
    }

    /// The `CONFigure?` reply.
    fn configuration(&mut self) -> Result<Configuration, Error> {
        let reply = self.query("CONFigure?")?;
        in_step("CONFigure?", &reply, parse_configure(&reply))
    }

    /// The one place that sends a query: a text of `QUERIES` and its reply.
    fn query(&mut self, text: &'static str) -> Result<String, Error> {
        assert!(QUERIES.contains(&text), "'{text}' is not in QUERIES");
        Ok(self.client.query_text(text)?)
    }
}

/// Maker, model, serial number and firmware, at the first three commas of the `*IDN?` reply. The
/// model has to start with `DM858`, which takes in the DM858E.
fn parse_identity(reply: &str) -> Result<Identity, Error> {
    let fields: Vec<&str> = reply.splitn(4, ',').map(str::trim).collect();
    let &[maker, model, serial, firmware] = fields.as_slice() else {
        return Err(Error::Reply {
            query: "*IDN?",
            reply: reply.to_string(),
        });
    };
    if !model.starts_with("DM858") {
        return Err(Error::OtherModel(model.to_string()));
    }
    Ok(Identity {
        maker: maker.to_string(),
        model: model.to_string(),
        serial: serial.to_string(),
        firmware: firmware.to_string(),
    })
}

/// `parsed`, the reply to `query` as its own parser read it. A reply the parser refused that has
/// the form of another query's reply is `Error::OutOfStep`: only a reply that came late explains
/// it. Any other refused reply stays the parser's error.
fn in_step<T>(query: &'static str, reply: &str, parsed: Result<T, Error>) -> Result<T, Error> {
    parsed.map_err(|error| {
        if answers_another_query(query, reply) {
            Error::OutOfStep {
                query,
                reply: reply.to_string(),
            }
        } else {
            error
        }
    })
}

/// `reading` as a poll takes it between the `CONFigure?` replies `before` and `after`: none if
/// they differ, or if the function of its token and the function of their word are both known
/// and differ, as the range or the function moved between the queries; with the range of the
/// setup if both are known and the same; else, the word or the token unknown, without a range,
/// so that the page shows it as sent.
fn taken(before: &Configuration, reading: Reading, after: &Configuration) -> Option<Reading> {
    if before != after {
        return None;
    }
    let range = match (reading.function(), after.function()) {
        (Some(token), Some(word)) if token != word => return None,
        (Some(_), Some(_)) => after.range(),
        _ => None,
    };
    Some(Reading { range, ..reading })
}

/// Whether `reply` has the form of a reply to another query than `query`: for `DATA:LAST?`, the
/// form of a setup reply (`CONFigure?`, a range switch or a rate); for a setup query, the form
/// of a reading.
fn answers_another_query(query: &'static str, reply: &str) -> bool {
    if query == "DATA:LAST?" {
        parse_configure(reply).is_ok()
            || parse_switch(query, reply).is_ok()
            || parse_number(query, reply).is_ok()
    } else {
        parse_reading(reply, 0.0).is_ok()
    }
}

/// Whether `text` has the form of the multimeter's numbers: an optional sign, digits, a decimal
/// point, digits, `E`, an optional sign and digits, as `7.50817322E+01` and `9.9E37`.
fn has_number_form(text: &str) -> bool {
    fn digits(part: &str) -> bool {
        !part.is_empty() && part.bytes().all(|byte| byte.is_ascii_digit())
    }
    fn unsigned(part: &str) -> &str {
        part.strip_prefix(['+', '-']).unwrap_or(part)
    }
    let Some((mantissa, exponent)) = text.split_once('E') else {
        return false;
    };
    let Some((whole, fraction)) = unsigned(mantissa).split_once('.') else {
        return false;
    };
    digits(whole) && digits(fraction) && digits(unsigned(exponent))
}

/// A `DATA:LAST?` reply: a number in the multimeter's form and the token of its function, such
/// as `7.50817322E+01 VDC`. Any other number is refused, among them a tail that a reply split
/// across its deadline could leave (`0817322E+01 VDC`), and a number that is not finite: Rust
/// reads `NAN` and `inf` as numbers.
fn parse_reading(reply: &str, t: f64) -> Result<Reading, Error> {
    let refused = || Error::Reply {
        query: "DATA:LAST?",
        reply: reply.to_string(),
    };
    let mut words = reply.split_whitespace();
    let (Some(number), Some(token), None) = (words.next(), words.next(), words.next()) else {
        return Err(refused());
    };
    if !has_number_form(number) {
        return Err(refused());
    }
    let value = number
        .parse::<f64>()
        .ok()
        .filter(|value| value.is_finite())
        .ok_or_else(refused)?;
    Ok(Reading {
        t,
        value,
        number: number.to_string(),
        token: token.to_string(),
        range: None,
    })
}

/// A `CONFigure?` reply: the function's word, which starts with a letter, and the numbers after
/// it, separated by commas, such as `VOLT 1.00000000E-01,1.00000000E-06`. A reply that starts
/// with a digit or a sign is a reading that came late, and is refused.
fn parse_configure(reply: &str) -> Result<Configuration, Error> {
    let refused = || Error::Reply {
        query: "CONFigure?",
        reply: reply.to_string(),
    };
    let mut words = reply.split_whitespace();
    let (Some(word), numbers, None) = (words.next(), words.next(), words.next()) else {
        return Err(refused());
    };
    if !word.starts_with(|c: char| c.is_ascii_alphabetic()) {
        return Err(refused());
    }
    let numbers = match numbers {
        Some(numbers) => numbers
            .split(',')
            .map(|number| number.parse::<f64>().ok().filter(|value| value.is_finite()))
            .collect::<Option<Vec<f64>>>()
            .ok_or_else(refused)?,
        None => Vec::new(),
    };
    Ok(Configuration {
        word: word.to_string(),
        numbers,
    })
}

/// A range switch's reply: `1` for auto range, `0` for a fixed one.
fn parse_switch(query: &'static str, reply: &str) -> Result<bool, Error> {
    match reply.trim() {
        "1" => Ok(true),
        "0" => Ok(false),
        _ => Err(Error::Reply {
            query,
            reply: reply.to_string(),
        }),
    }
}

/// A rate's reply: a finite number of power line cycles.
fn parse_number(query: &'static str, reply: &str) -> Result<f64, Error> {
    reply
        .trim()
        .parse::<f64>()
        .ok()
        .filter(|value| value.is_finite())
        .ok_or_else(|| Error::Reply {
            query,
            reply: reply.to_string(),
        })
}

#[cfg(test)]
mod tests {
    use std::thread;
    use std::time::{Duration, Instant};

    use super::{
        Configuration, Error, QUERIES, RigolDm858, in_step, line, parse_configure, parse_identity,
        parse_number, parse_reading, parse_switch, taken,
    };
    use crate::devices::rigol_dm858::fake::{Answer, FakeMultimeter, IDENTITY, session, settable};
    use crate::devices::rigol_dm858::model::{
        Config, DEFAULT_PORT, DEFAULT_TIMEOUT_MS, Function, Identity, NO_VALUE, Rate, Reading,
        Setup, WRITES_REVISION, Write,
    };

    /// The driver on a new connection to `fake`, with a reply deadline of `timeout_ms`.
    fn connect(fake: &FakeMultimeter, timeout_ms: u64) -> RigolDm858 {
        let config = Config {
            host: "127.0.0.1".to_string(),
            port: fake.port(),
            timeout_ms,
        };
        RigolDm858::connect(&config).unwrap()
    }

    /// The lines `fake` read, without their connection's number.
    fn lines(fake: &FakeMultimeter) -> Vec<String> {
        fake.lines().into_iter().map(|(_, line)| line).collect()
    }

    #[test]
    fn parses_the_identity_captured_from_dm858() {
        let identity =
            parse_identity("Rigol Technologies,DM858,DM8A000000000,00.01.00.00.22").unwrap();
        assert_eq!(
            (
                identity.maker.as_str(),
                identity.model.as_str(),
                identity.serial.as_str(),
                identity.firmware.as_str()
            ),
            (
                "Rigol Technologies",
                "DM858",
                "DM8A000000000",
                "00.01.00.00.22"
            )
        );
    }

    #[test]
    fn refuses_an_identity_of_another_model_or_with_fewer_fields() {
        let other = parse_identity("RIGOL TECHNOLOGIES,DHO924S,DHO9S254400123,00.01.04");
        assert!(matches!(other, Err(Error::OtherModel(model)) if model == "DHO924S"));
        assert!(matches!(
            parse_identity("Rigol Technologies,DM858"),
            Err(Error::Reply { .. })
        ));
        // The DM858E is the same series; nobody has seen one answer.
        assert!(parse_identity("Rigol Technologies,DM858E,DM8E000000000,00.01.00.00.22").is_ok());
    }

    #[test]
    fn parses_readings_of_the_eight_functions_captured_from_dm858() {
        for (reply, value, number, token) in [
            ("7.50817322E+01 VDC", 75.0817322, "7.50817322E+01", "VDC"),
            (
                "-5.77004475E-03 ADC",
                -0.00577004475,
                "-5.77004475E-03",
                "ADC",
            ),
            ("1.88689304E-01 VAC", 0.188689304, "1.88689304E-01", "VAC"),
            ("0.00000000E+00 VAC", 0.0, "0.00000000E+00", "VAC"),
            ("1.11788700E-06 AAC", 1.117887e-6, "1.11788700E-06", "AAC"),
            ("9.90000000E+37 OHMS", NO_VALUE, "9.90000000E+37", "OHMS"),
            ("9.90000000E+37 CONT", NO_VALUE, "9.90000000E+37", "CONT"),
            ("1.60763339E-01 CAP", 0.160763339, "1.60763339E-01", "CAP"),
            ("4.99962995E+01 FREQ", 49.9962995, "4.99962995E+01", "FREQ"),
        ] {
            let reading = parse_reading(reply, 1.5).unwrap();
            assert_eq!((reading.t, reading.value), (1.5, value), "{reply}");
            assert_eq!(
                (reading.number.as_str(), reading.token.as_str()),
                (number, token)
            );
        }
    }

    #[test]
    fn takes_the_short_spelling_of_no_value_as_the_programming_guide_documents() {
        assert!(parse_reading("9.9E37 VDC", 0.0).unwrap().is_no_value());
    }

    #[test]
    fn refuses_a_number_that_is_not_finite() {
        for reply in ["NAN VDC", "nan VDC", "inf VDC", "-INF VDC", "infinity VDC"] {
            assert!(
                matches!(parse_reading(reply, 0.0), Err(Error::Reply { .. })),
                "{reply}"
            );
        }
    }

    #[test]
    fn refuses_a_reply_that_is_no_number_and_a_token() {
        for reply in [
            "",
            "VDC",
            "7.50817322E+01",
            "7.5 V DC",
            "VOLT 1.00000000E-01,1.00000000E-06",
            "\"FREQ\"",
        ] {
            let refused = parse_reading(reply, 0.0);
            assert!(
                matches!(&refused, Err(Error::Reply { query: "DATA:LAST?", reply: text }) if text == reply),
                "{reply}"
            );
        }
    }

    #[test]
    fn takes_a_number_only_in_the_form_the_multimeter_sends() {
        // A tail that a reply split across its deadline can leave, and numbers without a point
        // or without an exponent after `E`.
        for reply in [
            "0817322E+01 VDC",
            "75 VDC",
            "1e5 VDC",
            "7.5 VDC",
            ".5E+01 VDC",
            "7.E+01 VDC",
            "7.5e+01 VDC",
            "7.5E VDC",
        ] {
            let refused = parse_reading(reply, 0.0);
            assert!(
                matches!(&refused, Err(Error::Reply { query: "DATA:LAST?", reply: text }) if text == reply),
                "{reply}"
            );
        }
        for reply in ["-5.77004475E-03 ADC", "+1.0E0 VDC", "9.9E37 VDC"] {
            assert!(parse_reading(reply, 0.0).is_ok(), "{reply}");
        }
    }

    #[test]
    fn a_reply_in_the_form_of_another_querys_is_out_of_step() {
        let out_of_step = |result: Result<(), Error>, query: &str, reply: &str| matches!(result, Err(Error::OutOfStep { query: asked, reply: text }) if asked == query && text == reply);
        // `DATA:LAST?` answered as the setup queries were answered at the bench.
        for reply in [
            "VOLT 1.00000000E-01,1.00000000E-06",
            "CONT",
            "FREQ",
            "1",
            "0",
            "2.00000000E+01",
        ] {
            let read = in_step("DATA:LAST?", reply, parse_reading(reply, 0.0));
            assert!(out_of_step(read.map(drop), "DATA:LAST?", reply), "{reply}");
        }
        // The setup queries answered with a reading.
        let reading = "7.50817322E+01 VDC";
        let configure = in_step("CONFigure?", reading, parse_configure(reading));
        assert!(out_of_step(configure.map(drop), "CONFigure?", reading));
        let query = "VOLTage:DC:RANGe:AUTO?";
        let switch = in_step(query, reading, parse_switch(query, reading));
        assert!(out_of_step(switch.map(drop), query, reading));
        let query = "VOLTage:DC:NPLC?";
        let rate = in_step(query, reading, parse_number(query, reading));
        assert!(out_of_step(rate.map(drop), query, reading));

        // Any other reply a parser refuses stays a failed query.
        for reply in ["NAN VDC", "", "0817322E+01 VDC"] {
            let read = in_step("DATA:LAST?", reply, parse_reading(reply, 0.0));
            assert!(matches!(read, Err(Error::Reply { .. })), "{reply}");
        }
        for reply in ["", "VOLT x"] {
            let configure = in_step("CONFigure?", reply, parse_configure(reply));
            assert!(matches!(configure, Err(Error::Reply { .. })), "{reply}");
        }
        let query = "VOLTage:DC:RANGe:AUTO?";
        let switch = in_step(query, "ON", parse_switch(query, "ON"));
        assert!(matches!(switch, Err(Error::Reply { .. })));
        let query = "VOLTage:DC:NPLC?";
        let rate = in_step(query, "NAN", parse_number(query, "NAN"));
        assert!(matches!(rate, Err(Error::Reply { .. })));

        let error = Error::OutOfStep {
            query: "CONFigure?",
            reply: reading.to_string(),
        };
        assert_eq!(
            error.to_string(),
            "the multimeter's replies are out of step: CONFigure? got '7.50817322E+01 VDC', the \
             reply to another query; connect again"
        );
    }

    #[test]
    fn refuses_a_reading_where_the_setup_was_asked() {
        // A late reply to `DATA:LAST?`: no function word starts with a digit or a sign.
        for reply in [
            "7.50817322E+01 VDC",
            "-5.77004475E-03 ADC",
            "9.90000000E+37 OHMS",
            "",
            "VOLT x",
        ] {
            assert!(
                matches!(
                    parse_configure(reply),
                    Err(Error::Reply {
                        query: "CONFigure?",
                        ..
                    })
                ),
                "{reply}"
            );
        }
        let read = |word: &str, numbers: Vec<f64>| Configuration {
            word: word.to_string(),
            numbers,
        };
        assert_eq!(
            parse_configure("VOLT:AC 1.00000000E-01,1.00000000E-06").unwrap(),
            read("VOLT:AC", vec![0.1, 1e-6])
        );
        assert_eq!(
            parse_configure("CAP 1.00000000E-06").unwrap(),
            read("CAP", vec![1e-6])
        );
        assert_eq!(parse_configure("CONT").unwrap(), read("CONT", vec![]));
    }

    #[test]
    fn identifies_and_reads_over_one_connection() {
        // Connect opens the connection and sends nothing.
        let quiet = FakeMultimeter::start(session(&["7.50817322E+01 VDC"]));
        drop(connect(&quiet, 500));
        // The fake takes a connection on a thread of its own: once it has, `lines` waits for the
        // connection's end, so a line sent before the drop would be in its log.
        let deadline = Instant::now() + Duration::from_secs(5);
        while quiet.connections() == 0 && Instant::now() < deadline {
            thread::yield_now();
        }
        assert_eq!(quiet.connections(), 1);
        assert_eq!(quiet.lines(), Vec::<(usize, String)>::new());

        let fake = FakeMultimeter::start(session(&["7.50817322E+01 VDC"]));
        let mut meter = connect(&fake, 500);
        assert_eq!(
            meter.identify().unwrap(),
            Identity {
                maker: "Rigol Technologies".to_string(),
                model: "DM858".to_string(),
                serial: "DM8A000000000".to_string(),
                firmware: "00.01.00.00.22".to_string(),
            }
        );
        let readings = [meter.read(0.5).unwrap().1, meter.read(1.0).unwrap().1];
        for (reading, t) in readings.iter().zip([0.5, 1.0]) {
            let reading = reading.as_ref().unwrap();
            let read = (reading.t, reading.value, reading.token.as_str());
            assert_eq!(read, (t, 75.0817322, "VDC"));
            // 75 mV on the 100 mV range.
            assert_eq!(reading.range, Some(0.1));
        }
        drop(meter);
        let poll = ["CONFigure?", "DATA:LAST?", "CONFigure?"];
        let mut sent = vec!["*IDN?"];
        sent.extend(poll);
        sent.extend(poll);
        let expected: Vec<(usize, String)> =
            sent.iter().map(|line| (0, line.to_string())).collect();
        assert_eq!(fake.lines(), expected);
        assert_eq!(fake.connections(), 1);
    }

    #[test]
    fn reads_the_setup_of_each_function_captured_from_dm858() {
        use Function::*;
        let (dc_v, ac_v) = ("VOLTage:DC:RANGe:AUTO?", "VOLTage:AC:RANGe:AUTO?");
        let (dc_i, ac_i) = ("CURRent:DC:RANGe:AUTO?", "CURRent:AC:RANGe:AUTO?");
        let (ohm, cap) = ("RESistance:RANGe:AUTO?", "CAPacitance:RANGe:AUTO?");
        let (dc_v_rate, dc_i_rate) = ("VOLTage:DC:NPLC?", "CURRent:DC:NPLC?");
        let ohm_rate = "RESistance:NPLC?";
        let rows: [(&'static [&'static str], Setup, &[&str]); 8] = [
            (
                &["7.50817322E+01 VDC"],
                Setup {
                    function: DcVoltage,
                    range: Some(0.1),
                    auto_range: Some(true),
                    nplc: Some(20.0),
                },
                &[dc_v, dc_v_rate],
            ),
            (
                &["1.88689304E-01 VAC"],
                Setup {
                    function: AcVoltage,
                    range: Some(0.1),
                    auto_range: Some(true),
                    nplc: None,
                },
                &[ac_v],
            ),
            (
                &["-5.77004475E-03 ADC"],
                Setup {
                    function: DcCurrent,
                    range: Some(1e-4),
                    auto_range: Some(true),
                    nplc: Some(20.0),
                },
                &[dc_i, dc_i_rate],
            ),
            (
                &["1.11788700E-06 AAC"],
                Setup {
                    function: AcCurrent,
                    range: Some(1e-4),
                    auto_range: Some(true),
                    nplc: None,
                },
                &[ac_i],
            ),
            (
                &["9.90000000E+37 OHMS"],
                Setup {
                    function: Resistance,
                    range: Some(1e8),
                    auto_range: Some(true),
                    nplc: Some(20.0),
                },
                &[ohm, ohm_rate],
            ),
            (
                &["9.90000000E+37 CONT"],
                Setup {
                    function: Continuity,
                    range: None,
                    auto_range: None,
                    nplc: None,
                },
                &[],
            ),
            (
                &["1.60763339E-01 CAP"],
                Setup {
                    function: Capacitance,
                    range: Some(1e-6),
                    auto_range: Some(true),
                    nplc: None,
                },
                &[cap],
            ),
            (
                &["4.99962995E+01 FREQ"],
                Setup {
                    function: Frequency,
                    range: None,
                    auto_range: None,
                    nplc: None,
                },
                &[],
            ),
        ];
        for (readings, setup, queries) in rows {
            let fake = FakeMultimeter::start(session(readings));
            let mut meter = connect(&fake, 500);
            let (configuration, reading) = meter.read(0.0).unwrap();
            let reading = reading.unwrap();
            assert_eq!(reading.function(), Some(setup.function), "{readings:?}");
            assert_eq!(reading.range, setup.range, "{readings:?}");
            assert_eq!(
                meter.setup(&configuration).unwrap(),
                Some(setup),
                "{readings:?}"
            );
            drop(meter);
            let mut expected = vec!["CONFigure?", "DATA:LAST?", "CONFigure?"];
            expected.extend(queries);
            assert_eq!(lines(&fake), expected, "{readings:?}");
        }
    }

    #[test]
    fn a_function_the_driver_does_not_know_has_no_setup() {
        let fake = FakeMultimeter::start(session(&["1.00000000E+00 XYZ"]));
        let mut meter = connect(&fake, 500);
        let (configuration, reading) = meter.read(0.0).unwrap();
        // Neither its token nor its word is known: the reading is taken, without a range.
        let reading = reading.unwrap();
        assert_eq!((reading.token.as_str(), reading.range), ("XYZ", None));
        assert_eq!(meter.setup(&configuration).unwrap(), None);
        drop(meter);
        assert_eq!(lines(&fake), ["CONFigure?", "DATA:LAST?", "CONFigure?"]);
    }

    #[test]
    fn a_query_without_a_reply_fails_after_the_timeout() {
        let fake = FakeMultimeter::start(|_| Answer::Silent);
        let mut meter = connect(&fake, 200);
        let failed = meter.identify();
        assert!(matches!(&failed, Err(Error::Scpi(_))), "{failed:?}");
        let text = failed.unwrap_err().to_string();
        assert!(text.starts_with("timeout"), "{text}");
    }

    #[test]
    fn a_reply_that_is_no_switch_or_no_number_fails_its_query() {
        for (query, reply) in [
            ("VOLTage:DC:RANGe:AUTO?", "ON"),
            ("VOLTage:DC:NPLC?", "NAN"),
        ] {
            let mut bench = session(&["7.50817322E+01 VDC"]);
            let fake = FakeMultimeter::start(move |line| {
                if line == query {
                    Answer::Line(reply.to_string())
                } else {
                    bench(line)
                }
            });
            let mut meter = connect(&fake, 500);
            let (configuration, _) = meter.read(0.0).unwrap();
            let failed = meter.setup(&configuration);
            assert!(
                matches!(&failed, Err(Error::Reply { query: asked, reply: text }) if *asked == query && text == reply),
                "{failed:?}"
            );
        }
    }

    #[test]
    fn a_reply_out_of_step_fails_its_query_as_out_of_step() {
        // The setup's reply where a reading was asked, and a reading where the setup was asked.
        for (query, reply) in [
            ("DATA:LAST?", "VOLT 1.00000000E-01,1.00000000E-06"),
            ("CONFigure?", "7.50817322E+01 VDC"),
            ("VOLTage:DC:NPLC?", "7.50817322E+01 VDC"),
        ] {
            let mut bench = session(&["7.50817322E+01 VDC"]);
            let fake = FakeMultimeter::start(move |line| {
                if line == query {
                    Answer::Line(reply.to_string())
                } else {
                    bench(line)
                }
            });
            let mut meter = connect(&fake, 500);
            let failed = if query == "VOLTage:DC:NPLC?" {
                let (configuration, _) = meter.read(0.0).unwrap();
                meter.setup(&configuration).map(drop)
            } else {
                meter.read(0.0).map(drop)
            };
            assert!(
                matches!(&failed, Err(Error::OutOfStep { query: asked, reply: text }) if *asked == query && text == reply),
                "{failed:?}"
            );
        }
    }

    /// The `CONFigure?` reply and the `DATA:LAST?` reply of a poll as `read` takes them, and the
    /// reading's value in the base unit.
    fn base_value(configure: &str, reply: &str) -> Option<f64> {
        let configuration = parse_configure(configure).unwrap();
        let reading = parse_reading(reply, 0.0).unwrap();
        let reading = taken(&configuration, reading, &configuration).unwrap();
        reading.base_value()
    }

    #[test]
    fn a_reading_is_in_the_unit_of_the_display_on_its_range_captured_from_dm858() {
        // One reading of each range at the bench, with a known source on each.
        for (configure, reply, value) in [
            (
                "VOLT 1.00000000E-01,1.00000000E-06",
                "4.55871451E+01 VDC",
                4.55871451E-02,
            ),
            (
                "VOLT 1.00000000E+02,1.00000000E-03",
                "4.99662234E+00 VDC",
                4.99662234,
            ),
            (
                "VOLT 1.00000000E+03,1.00000000E-02",
                "4.99305303E+00 VDC",
                4.99305303,
            ),
            (
                "VOLT:AC 1.00000000E-01,1.00000000E-06",
                "6.96284826E+01 VAC",
                6.96284826E-02,
            ),
            (
                "VOLT:AC 1.00000000E+00,1.00000000E-05",
                "7.07062522E-01 VAC",
                7.07062522E-01,
            ),
            (
                "VOLT:AC 1.00000000E+01,1.00000000E-04",
                "7.06057731E-01 VAC",
                7.06057731E-01,
            ),
            (
                "VOLT:AC 1.00000000E+02,1.00000000E-03",
                "6.66862835E-01 VAC",
                6.66862835E-01,
            ),
            (
                "VOLT:AC 7.50000000E+02,1.00000000E-02",
                "3.93872593E-01 VAC",
                3.93872593E-01,
            ),
            (
                "CURR 1.00000000E-04,1.00000000E-09",
                "5.01587462E+01 ADC",
                5.01587462E-05,
            ),
            (
                "CURR 1.00000000E-03,1.00000000E-08",
                "5.01687924E-02 ADC",
                5.01687924E-05,
            ),
            (
                "CURR 1.00000000E-02,1.00000000E-07",
                "4.93720608E+00 ADC",
                4.93720608E-03,
            ),
            (
                "CURR 1.00000000E-01,1.00000000E-06",
                "4.93804479E+00 ADC",
                4.93804479E-03,
            ),
            (
                "CURR 1.00000000E+00,1.00000000E-05",
                "4.94159545E-03 ADC",
                4.94159545E-03,
            ),
            (
                "CURR 1.00000000E+01,1.00000000E-04",
                "5.04352886E-03 ADC",
                5.04352886E-03,
            ),
            (
                "CURR:AC 1.00000000E-04,1.00000000E-09",
                "5.00424035E+01 AAC",
                5.00424035E-05,
            ),
            (
                "CURR:AC 1.00000000E-03,1.00000000E-08",
                "4.98294124E-02 AAC",
                4.98294124E-05,
            ),
            (
                "CURR:AC 1.00000000E-02,1.00000000E-07",
                "1.64777655E+00 AAC",
                1.64777655E-03,
            ),
            (
                "CURR:AC 1.00000000E-01,1.00000000E-06",
                "1.61120628E+00 AAC",
                1.61120628E-03,
            ),
            (
                "CURR:AC 1.00000000E+00,1.00000000E-05",
                "1.17040409E-03 AAC",
                1.17040409E-03,
            ),
            (
                "CURR:AC 1.00000000E+01,1.00000000E-04",
                "2.59600407E-04 AAC",
                2.59600407E-04,
            ),
            (
                "RES 1.00000000E+02,1.00000000E-03",
                "9.88457923E+01 OHMS",
                9.88457923E+01,
            ),
            (
                "RES 1.00000000E+03,1.00000000E-02",
                "9.89291185E-02 OHMS",
                9.89291185E+01,
            ),
            (
                "RES 1.00000000E+04,1.00000000E-01",
                "9.89642234E-02 OHMS",
                9.89642234E+01,
            ),
            (
                "RES 1.00000000E+05,1.00000000E+00",
                "1.00229284E-01 OHMS",
                1.00229284E+02,
            ),
            (
                "RES 1.00000000E+06,1.00000000E+01",
                "1.70122137E-04 OHMS",
                1.70122137E+02,
            ),
            (
                "RES 1.00000000E+07,1.00000000E+02",
                "9.92669935E-02 OHMS",
                9.92669935E+04,
            ),
            (
                "RES 1.00000000E+08,1.00000000E+03",
                "9.84498403E-02 OHMS",
                9.84498403E+04,
            ),
            ("CAP 1.00000000E-09", "1.76246937E-01 CAP", 1.76246937E-10),
            ("CAP 1.00000000E-08", "2.45540194E-01 CAP", 2.45540194E-10),
            ("CAP 1.00000000E-07", "2.74276069E-01 CAP", 2.74276069E-10),
            ("CAP 1.00000000E-06", "1.41080058E-01 CAP", 1.41080058E-07),
            ("CAP 1.00000000E-05", "1.41292575E-01 CAP", 1.41292575E-07),
            ("CAP 1.00000000E-04", "9.50222002E+01 CAP", 9.50222002E-05),
            ("CAP 1.00000000E-03", "1.02772788E-01 CAP", 1.02772788E-04),
            ("CAP 1.00000000E-02", "1.03093891E-01 CAP", 1.03093891E-04),
            ("CONT", "9.87712788E+01 CONT", 9.87712788E+01),
            ("CONT", "1.00852149E+03 CONT", 1.00852149E+03),
        ] {
            let got = base_value(configure, reply).unwrap_or(f64::NAN);
            let off = ((got - value) / value).abs();
            assert!(off < 1e-12, "{configure} | {reply}: {got}, not {value}");
        }
        // 100 Hz, 500 Hz, 1 kHz and 100 kHz: the display's Hz and kHz, which no reply says.
        for reply in [
            "9.99990526E+01 FREQ",
            "4.99996500E-01 FREQ",
            "9.99995085E-01 FREQ",
            "9.99993086E+01 FREQ",
        ] {
            assert_eq!(base_value("FREQ", reply), None, "{reply}");
        }
    }

    #[test]
    fn a_reading_is_taken_only_on_the_setup_before_and_after_it() {
        let read = |reply: &str| parse_reading(reply, 0.0).unwrap();
        let configure = |reply: &str| parse_configure(reply).unwrap();
        let hundred_mv = configure("VOLT 1.00000000E-01,1.00000000E-06");
        let one_v = configure("VOLT 1.00000000E+00,1.00000000E-05");
        // Auto range moved between the queries.
        assert_eq!(taken(&hundred_mv, read("4.55871451E+01 VDC"), &one_v), None);
        // The function moved: the token names another function than the setup's word.
        let current = configure("CURR 1.00000000E-04,1.00000000E-09");
        assert_eq!(taken(&current, read("4.55871451E+01 VDC"), &current), None);
        // The same setup and its token: with its range.
        let kept = taken(&hundred_mv, read("4.55871451E+01 VDC"), &hundred_mv);
        assert_eq!(kept.map(|reading| reading.range), Some(Some(0.1)));
        // The word or the token unknown: taken without a range, so the page shows it as sent.
        let four_wire = configure("FRES 1.00000000E+03,1.00000000E-02");
        for (setup, reply) in [
            (&four_wire, "1.00000000E+00 OHMS"),
            (&current, "1.0E+00 XYZ"),
            (&configure("XYZ"), "1.0E+00 XYZ"),
        ] {
            let reading = taken(setup, read(reply), setup);
            let reading = reading.unwrap_or_else(|| panic!("{setup:?} {reply}: not taken"));
            assert_eq!(
                (reading.range, reading.base_value()),
                (None, None),
                "{reply}"
            );
        }
    }

    #[test]
    fn every_text_of_the_list_is_a_query_without_a_value() {
        // The list itself, in its order: a text swapped for another fails here.
        assert_eq!(
            QUERIES,
            [
                "*IDN?",
                "DATA:LAST?",
                "CONFigure?",
                "VOLTage:DC:RANGe:AUTO?",
                "VOLTage:AC:RANGe:AUTO?",
                "CURRent:DC:RANGe:AUTO?",
                "CURRent:AC:RANGe:AUTO?",
                "RESistance:RANGe:AUTO?",
                "CAPacitance:RANGe:AUTO?",
                "VOLTage:DC:NPLC?",
                "CURRent:DC:NPLC?",
                "RESistance:NPLC?",
            ]
        );
        let never = [
            "READ", "MEAS", "INIT", "ABOR", "*TRG", "R?", "DATA:REM", "DATA2", "*RST", "*CLS",
            "SYST", "*ESR", "*STB", "FUNC", "UNIT",
        ];
        let upper: Vec<String> = QUERIES.iter().map(|q| q.to_ascii_uppercase()).collect();
        for (index, query) in upper.iter().enumerate() {
            assert!(query.ends_with('?'), "{query}");
            assert!(!query.contains(char::is_whitespace), "{query}");
            assert!(!upper[..index].contains(query), "{query} is there twice");
            for start in never {
                assert!(!query.starts_with(start), "{query}");
            }
            for part in ["CLE", "SEC"] {
                assert!(!query.contains(part), "{query}");
            }
            // The range itself comes with `CONFigure?`; only its switch is asked.
            assert!(!query.ends_with(":RANGE?"), "{query}");
        }
    }

    #[test]
    fn every_typed_write_is_one_of_the_pinned_lines() {
        // Every line a page can send the multimeter, in the order of `Write::all`. A changed line
        // changes what an unlock of control vouches for.
        assert_eq!(WRITES_REVISION, 1);
        let pinned = [
            "FUNCtion \"VOLTage:DC\"",
            "FUNCtion \"VOLTage:AC\"",
            "FUNCtion \"CURRent:DC\"",
            "FUNCtion \"CURRent:AC\"",
            "FUNCtion \"RESistance\"",
            "FUNCtion \"CONTinuity\"",
            "FUNCtion \"CAPacitance\"",
            "FUNCtion \"FREQuency\"",
            "VOLTage:DC:RANGe:AUTO ON",
            "VOLTage:DC:RANGe 0.1",
            "VOLTage:DC:RANGe 1",
            "VOLTage:DC:RANGe 10",
            "VOLTage:DC:RANGe 100",
            "VOLTage:DC:RANGe 1000",
            "VOLTage:AC:RANGe:AUTO ON",
            "VOLTage:AC:RANGe 0.1",
            "VOLTage:AC:RANGe 1",
            "VOLTage:AC:RANGe 10",
            "VOLTage:AC:RANGe 100",
            "VOLTage:AC:RANGe 750",
            "CURRent:DC:RANGe:AUTO ON",
            "CURRent:DC:RANGe 0.0001",
            "CURRent:DC:RANGe 0.001",
            "CURRent:DC:RANGe 0.01",
            "CURRent:DC:RANGe 0.1",
            "CURRent:DC:RANGe 1",
            "CURRent:DC:RANGe 10",
            "CURRent:AC:RANGe:AUTO ON",
            "CURRent:AC:RANGe 0.0001",
            "CURRent:AC:RANGe 0.001",
            "CURRent:AC:RANGe 0.01",
            "CURRent:AC:RANGe 0.1",
            "CURRent:AC:RANGe 1",
            "CURRent:AC:RANGe 10",
            "RESistance:RANGe:AUTO ON",
            "RESistance:RANGe 100",
            "RESistance:RANGe 1000",
            "RESistance:RANGe 10000",
            "RESistance:RANGe 100000",
            "RESistance:RANGe 1000000",
            "RESistance:RANGe 10000000",
            "RESistance:RANGe 100000000",
            "CAPacitance:RANGe:AUTO ON",
            "CAPacitance:RANGe 0.000000001",
            "CAPacitance:RANGe 0.00000001",
            "CAPacitance:RANGe 0.0000001",
            "CAPacitance:RANGe 0.000001",
            "CAPacitance:RANGe 0.00001",
            "CAPacitance:RANGe 0.0001",
            "CAPacitance:RANGe 0.001",
            "CAPacitance:RANGe 0.01",
            "VOLTage:DC:NPLC 20",
            "VOLTage:DC:NPLC 5",
            "VOLTage:DC:NPLC 0.4",
            "CURRent:DC:NPLC 20",
            "CURRent:DC:NPLC 5",
            "CURRent:DC:NPLC 0.4",
            "RESistance:NPLC 20",
            "RESistance:NPLC 5",
            "RESistance:NPLC 0.4",
        ];
        let lines: Vec<Option<String>> = Write::all().into_iter().map(line).collect();
        let expected: Vec<Option<String>> =
            pinned.iter().map(|text| Some(text.to_string())).collect();
        assert_eq!(lines, expected);
        for text in pinned {
            assert!(!text.ends_with('?'), "{text}");
            assert!(!QUERIES.contains(&text), "{text}");
        }
    }

    #[test]
    fn each_kind_of_write_shows_in_the_setup_read_after_it() {
        use Function::*;
        let fake = FakeMultimeter::start(settable());
        let mut meter = connect(&fake, 500);
        let mut setup_after = |write: Write| {
            meter.write(write).unwrap();
            meter.read_setup().unwrap().1
        };
        let setup = |function, range: f64, auto_range: bool, nplc: f64| {
            Some(Setup {
                function,
                range: Some(range),
                auto_range: Some(auto_range),
                nplc: Some(nplc),
            })
        };
        let resistance = setup(Resistance, 1e8, true, 20.0);
        assert_eq!(setup_after(Write::Function(Resistance)), resistance);
        // A range of another function than the multimeter's leaves its setup as it is.
        assert_eq!(setup_after(Write::Range(DcVoltage, 10.0)), resistance);
        let ten_volt = setup(DcVoltage, 10.0, false, 20.0);
        assert_eq!(setup_after(Write::Function(DcVoltage)), ten_volt);
        let auto = setup(DcVoltage, 0.1, true, 20.0);
        assert_eq!(setup_after(Write::AutoRange(DcVoltage)), auto);
        let fast = setup(DcVoltage, 0.1, true, 0.4);
        assert_eq!(setup_after(Write::Rate(DcVoltage, Rate::Fast)), fast);
        drop(meter);

        let read_back = |function: &'static str| {
            [
                "CONFigure?".to_string(),
                format!("{function}:RANGe:AUTO?"),
                format!("{function}:NPLC?"),
            ]
        };
        let mut expected = Vec::new();
        for (written, function) in [
            ("FUNCtion \"RESistance\"", "RESistance"),
            ("VOLTage:DC:RANGe 10", "RESistance"),
            ("FUNCtion \"VOLTage:DC\"", "VOLTage:DC"),
            ("VOLTage:DC:RANGe:AUTO ON", "VOLTage:DC"),
            ("VOLTage:DC:NPLC 0.4", "VOLTage:DC"),
        ] {
            expected.push(written.to_string());
            expected.extend(read_back(function));
        }
        assert_eq!(lines(&fake), expected);
    }

    #[test]
    fn a_write_the_function_has_no_command_for_sends_nothing() {
        use Function::*;
        let fake = FakeMultimeter::start(settable());
        let mut meter = connect(&fake, 500);
        for write in [
            Write::Range(Continuity, 1.0),
            Write::AutoRange(Frequency),
            Write::Rate(AcVoltage, Rate::Fast),
            // A range the bench did not measure.
            Write::Range(DcVoltage, 2.0),
        ] {
            let refused = meter.write(write);
            assert!(
                matches!(refused, Err(Error::NoCommand)),
                "{write:?}: {refused:?}"
            );
        }
        drop(meter);
        // Once the fake has taken the connection, `lines` waits for its end.
        let deadline = Instant::now() + Duration::from_secs(5);
        while fake.connections() == 0 && Instant::now() < deadline {
            thread::yield_now();
        }
        assert_eq!(fake.connections(), 1);
        assert_eq!(lines(&fake), Vec::<String>::new());
        assert_eq!(
            Error::NoCommand.to_string(),
            "the function has no such setting"
        );
    }

    /// A fake over `settable` that answers each `*IDN?` with `answer`.
    fn identity_answered(answer: impl Fn() -> Answer + Send + 'static) -> FakeMultimeter {
        let mut multimeter = settable();
        FakeMultimeter::start(move |line| match line {
            "*IDN?" => answer(),
            _ => multimeter(line),
        })
    }

    #[test]
    fn the_proof_drops_late_lines_until_the_identity() {
        // A late reply to the console's query arrives before the identity, in the same write.
        let fake = identity_answered(|| Answer::Line(format!("\"VOLT\"\n{IDENTITY}")));
        let mut meter = connect(&fake, 500);
        let identity = parse_identity(IDENTITY).unwrap();
        assert_eq!(meter.prove_in_step(&identity).unwrap(), ["\"VOLT\""]);
        // The replies are in step again.
        let reading = meter.read(0.0).unwrap().1.unwrap();
        assert_eq!(reading.number, "7.50817322E+01");
        drop(meter);
        assert_eq!(
            lines(&fake),
            ["*IDN?", "CONFigure?", "DATA:LAST?", "CONFigure?"]
        );
    }

    #[test]
    fn the_proof_fails_without_the_identity_in_time() {
        let identity = parse_identity(IDENTITY).unwrap();
        let other = "Rigol Technologies,DM858,DM8A000000001,00.01.00.00.22";
        let silent = identity_answered(|| Answer::Silent);
        let another = identity_answered(move || Answer::Line(other.to_string()));
        for fake in [silent, another] {
            let mut meter = connect(&fake, 200);
            let started = Instant::now();
            let proof = meter.prove_in_step(&identity);
            let took = started.elapsed();
            assert!(matches!(proof, Err(Error::Unproven)), "{proof:?}");
            // The timeout, and the short wait of the client after it.
            assert!(
                (Duration::from_millis(200)..Duration::from_secs(2)).contains(&took),
                "{took:?}"
            );
        }
        assert_eq!(
            Error::Unproven.to_string(),
            "the multimeter did not answer *IDN? as itself after the console's line, so its \
             replies may be out of step; connect again"
        );
        assert_eq!(Error::Refused("Not sent").to_string(), "Not sent");
    }

    /// Reads once from a DM858 and prints what it read; it sends only texts of `QUERIES`, and the
    /// multimeter's keys are locked while it runs:
    /// `DM858_HOST=<address> cargo test dm858_hardware -- --ignored`.
    #[test]
    #[ignore = "needs a DM858 on DM858_HOST"]
    fn dm858_hardware_reads() {
        let host = std::env::var("DM858_HOST").expect("DM858_HOST: the multimeter's address");
        let port = std::env::var("DM858_PORT").map_or(DEFAULT_PORT, |port| port.parse().unwrap());
        let config = Config {
            host,
            port,
            timeout_ms: DEFAULT_TIMEOUT_MS,
        };
        let mut meter = RigolDm858::connect(&config).unwrap();
        println!("{:?}", meter.identify().unwrap());
        let (configuration, reading) = meter.read(0.0).unwrap();
        let base_value = reading.as_ref().and_then(Reading::base_value);
        println!("{reading:?}, in the base unit: {base_value:?}");
        println!("{:?}", meter.setup(&configuration).unwrap());
    }
}
