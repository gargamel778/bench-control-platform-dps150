//! The DM858's operations over SCPI on its TCP socket: the twelve queries the app may send, and
//! the parsers of their replies. Nothing here changes the multimeter.

use thiserror::Error;

use super::model::{Config, Function, Identity, Reading, Setup};
use crate::protocol::scpi::{ScpiClient, ScpiError};
use crate::transport::tcp::TcpConnection;

/// Every text the app sends the multimeter, and nothing else is ever sent: each one a query that
/// only reads. `query` refuses any other text in debug builds, and the tests pin the list.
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

/// A DM858 on one open connection. While the connection is open, the multimeter locks its keys.
pub struct RigolDm858 {
    client: ScpiClient,
}

impl RigolDm858 {
    /// Opens the connection to the multimeter that `config` names; sends nothing.
    pub fn connect(config: &Config) -> Result<Self, Error> {
        let connection = TcpConnection::connect(&config.host, config.port, config.timeout())
            .map_err(ScpiError::from)?;
        Ok(Self {
            client: ScpiClient::new(connection),
        })
    }

    /// What the multimeter says of itself; an instrument of another model is an error.
    pub fn identify(&mut self) -> Result<Identity, Error> {
        parse_identity(&self.query("*IDN?")?)
    }

    /// The last reading, taken `t` seconds after the connection opened.
    pub fn read(&mut self, t: f64) -> Result<Reading, Error> {
        parse_reading(&self.query("DATA:LAST?")?, t)
    }

    /// The function, its range, whether the range is on auto and the rate, as set at the
    /// multimeter; `None` for a function whose setup the driver does not read, which then sends
    /// nothing more.
    pub fn setup(&mut self) -> Result<Option<Setup>, Error> {
        let (word, numbers) = parse_configure(&self.query("CONFigure?")?)?;
        let Some(row) = ROWS.iter().find(|row| row.word == word) else {
            return Ok(None);
        };
        let auto_range = match row.auto_range {
            Some(query) => Some(parse_switch(query, &self.query(query)?)?),
            None => None,
        };
        let nplc = match row.nplc {
            Some(query) => Some(parse_number(query, &self.query(query)?)?),
            None => None,
        };
        Ok(Some(Setup {
            function: row.function,
            // The first number is the range, in the functions that have one: those with a range
            // switch.
            range: row.auto_range.and(numbers.first().copied()),
            auto_range,
            nplc,
        }))
    }

    /// The one place that sends: a text of `QUERIES` and its reply.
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

/// A `DATA:LAST?` reply: a number and the token of its function, such as `7.50817322E+01 VDC`.
/// A number that is not finite is refused: Rust reads `NAN` and `inf` as numbers.
fn parse_reading(reply: &str, t: f64) -> Result<Reading, Error> {
    let refused = || Error::Reply {
        query: "DATA:LAST?",
        reply: reply.to_string(),
    };
    let mut words = reply.split_whitespace();
    let (Some(number), Some(token), None) = (words.next(), words.next(), words.next()) else {
        return Err(refused());
    };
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
    })
}

/// A `CONFigure?` reply: the function's word, which starts with a letter, and the numbers after
/// it, separated by commas, such as `VOLT 1.00000000E-01,1.00000000E-06`. A reply that starts
/// with a digit or a sign is a reading that came late, and is refused.
fn parse_configure(reply: &str) -> Result<(String, Vec<f64>), Error> {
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
    Ok((word.to_string(), numbers))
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

    use super::{Error, QUERIES, RigolDm858, parse_configure, parse_identity, parse_reading};
    use crate::devices::rigol_dm858::fake::{Answer, FakeMultimeter, session};
    use crate::devices::rigol_dm858::model::{
        Config, DEFAULT_PORT, DEFAULT_TIMEOUT_MS, Function, Identity, NO_VALUE, Setup,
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
        assert_eq!(
            parse_configure("VOLT:AC 1.00000000E-01,1.00000000E-06").unwrap(),
            ("VOLT:AC".to_string(), vec![0.1, 1e-6])
        );
        assert_eq!(
            parse_configure("CAP 1.00000000E-06").unwrap(),
            ("CAP".to_string(), vec![1e-6])
        );
        assert_eq!(
            parse_configure("CONT").unwrap(),
            ("CONT".to_string(), vec![])
        );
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
        let readings = [meter.read(0.5).unwrap(), meter.read(1.0).unwrap()];
        for (reading, t) in readings.iter().zip([0.5, 1.0]) {
            let read = (reading.t, reading.value, reading.token.as_str());
            assert_eq!(read, (t, 75.0817322, "VDC"));
        }
        drop(meter);
        let sent = ["*IDN?", "DATA:LAST?", "DATA:LAST?"];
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
            let reading = meter.read(0.0).unwrap();
            assert_eq!(reading.function(), Some(setup.function), "{readings:?}");
            assert_eq!(meter.setup().unwrap(), Some(setup), "{readings:?}");
            drop(meter);
            let mut expected = vec!["DATA:LAST?", "CONFigure?"];
            expected.extend(queries);
            assert_eq!(lines(&fake), expected, "{readings:?}");
        }
    }

    #[test]
    fn a_function_the_driver_does_not_know_has_no_setup() {
        let fake = FakeMultimeter::start(session(&["1.00000000E+00 XYZ"]));
        let mut meter = connect(&fake, 500);
        meter.read(0.0).unwrap();
        assert_eq!(meter.setup().unwrap(), None);
        drop(meter);
        assert_eq!(lines(&fake), ["DATA:LAST?", "CONFigure?"]);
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
            meter.read(0.0).unwrap();
            let failed = meter.setup();
            assert!(
                matches!(&failed, Err(Error::Reply { query: asked, reply: text }) if *asked == query && text == reply),
                "{failed:?}"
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
        println!("{:?}", meter.read(0.0).unwrap());
        println!("{:?}", meter.setup().unwrap());
    }
}
