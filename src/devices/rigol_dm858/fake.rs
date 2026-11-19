//! A fake DM858 on a local TCP port, for tests: it takes every connection, numbers it, logs each
//! line it reads and answers the line with the function it was started with, which keeps its state
//! from one line to the next. It serves one client at a time, and its log waits for every
//! connection to end, so that a test fails when a connection is left open. `session` answers as
//! the multimeter answered at the bench, each number in the unit its display uses on the range;
//! `settable` as one multimeter that keeps its settings and takes the writes it took at the bench.

use std::collections::HashMap;
use std::io::{BufRead, BufReader, Write};
use std::net::{Shutdown, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

/// How long `FakeMultimeter::lines` waits for connections that are still open.
const SETTLE: Duration = Duration::from_secs(5);

/// How long a connection waits for the connections before it to end before the fake answers it.
const TURN: Duration = Duration::from_secs(2);

/// What the fake says of itself: the bench's reply with a made-up serial number.
pub(crate) const IDENTITY: &str = "Rigol Technologies,DM858,DM8A000000000,00.01.00.00.22";

/// The fake's answer to one line.
pub(crate) enum Answer {
    /// A line of text; the fake adds the `\n`.
    Line(String),
    /// No answer, as to a query the multimeter does not know.
    Silent,
    /// No answer, and the connection ends, as when the multimeter is switched off.
    Close,
    /// A line of text that leaves only after the delay, as a reply that comes after its deadline;
    /// the lines after it wait for it.
    Late(Duration, String),
}

/// The function that answers each line, shared by every connection of the fake.
type Answers = Box<dyn FnMut(&str) -> Answer + Send>;

/// A server on `127.0.0.1` that serves every connection on a thread of its own until it is
/// dropped. It answers a connection only once every connection taken before it has ended, so that
/// a client that opens a connection before it has closed the one before gets no answer.
pub(crate) struct FakeMultimeter {
    port: u16,
    shared: Arc<Shared>,
    acceptor: Option<JoinHandle<()>>,
}

struct Shared {
    log: Mutex<Log>,
    /// Signalled when a connection ends.
    ended: Condvar,
    stopping: AtomicBool,
    answers: Mutex<Answers>,
}

#[derive(Default)]
struct Log {
    lines: Vec<(usize, String)>,
    /// Connections taken so far.
    accepted: usize,
    /// Connections that ended: their client closed them, the answer closed them, or a read or a
    /// write failed.
    ended: usize,
    /// The connections that have not ended, by number: a second handle on each, to end it when
    /// the fake is dropped, and its thread.
    open: HashMap<usize, (Option<TcpStream>, JoinHandle<()>)>,
}

impl Shared {
    fn log(&self) -> MutexGuard<'_, Log> {
        self.log.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn answer(&self, line: &str) -> Answer {
        let mut answers = self.answers.lock().unwrap_or_else(PoisonError::into_inner);
        answers(line)
    }

    /// Waits, at most `TURN`, until every connection taken before `number` has ended; whether
    /// they did.
    fn wait_turn(&self, number: usize) -> bool {
        let deadline = Instant::now() + TURN;
        let mut log = self.log();
        while log.open.keys().any(|&earlier| earlier < number) {
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return false;
            }
            log = self
                .ended
                .wait_timeout(log, left)
                .unwrap_or_else(PoisonError::into_inner)
                .0;
        }
        true
    }
}

impl FakeMultimeter {
    /// Listens on a free port of `127.0.0.1`; `answer` gives the answer to each line, of any
    /// connection, in the order the lines arrive.
    pub(crate) fn start(answer: impl FnMut(&str) -> Answer + Send + 'static) -> Self {
        let listener =
            TcpListener::bind("127.0.0.1:0").expect("the fake multimeter gets a local port");
        let port = listener
            .local_addr()
            .expect("a bound listener has an address")
            .port();
        let shared = Arc::new(Shared {
            log: Mutex::default(),
            ended: Condvar::new(),
            stopping: AtomicBool::new(false),
            answers: Mutex::new(Box::new(answer)),
        });
        let acceptor = {
            let shared = Arc::clone(&shared);
            thread::spawn(move || accept(&listener, &shared))
        };
        Self {
            port,
            shared,
            acceptor: Some(acceptor),
        }
    }

    pub(crate) fn port(&self) -> u16 {
        self.port
    }

    /// Every line read so far, in the order the lines arrived: the number of its connection
    /// (from 0, in the order the fake took them) and the line without its `\n`. Waits first, at
    /// most `SETTLE`, until each connection taken so far has ended, so that no line written
    /// before a close is missing; panics with the connections still open after that, since a
    /// client asks for the lines only after it closed its connection.
    pub(crate) fn lines(&self) -> Vec<(usize, String)> {
        let deadline = Instant::now() + SETTLE;
        let mut log = self.shared.log();
        while log.ended < log.accepted {
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                break;
            }
            log = self
                .shared
                .ended
                .wait_timeout(log, left)
                .unwrap_or_else(PoisonError::into_inner)
                .0;
        }
        if log.ended < log.accepted {
            let mut open: Vec<usize> = log.open.keys().copied().collect();
            open.sort_unstable();
            drop(log);
            panic!("the fake multimeter's connections {open:?} are still open after {SETTLE:?}");
        }
        log.lines.clone()
    }

    /// How many connections the fake has taken so far.
    pub(crate) fn connections(&self) -> usize {
        self.shared.log().accepted
    }
}

impl Drop for FakeMultimeter {
    fn drop(&mut self) {
        self.shared.stopping.store(true, Ordering::SeqCst);
        // A connection of its own wakes the accept loop, which then sees `stopping` and ends.
        if TcpStream::connect(("127.0.0.1", self.port)).is_ok()
            && let Some(acceptor) = self.acceptor.take()
        {
            let _ = acceptor.join();
        }
        let open = std::mem::take(&mut self.shared.log().open);
        for (stream, thread) in open.into_values() {
            if let Some(stream) = stream {
                let _ = stream.shutdown(Shutdown::Both);
            }
            let _ = thread.join();
        }
    }
}

/// Takes the connections until the fake is dropped; each gets the next number and a thread.
fn accept(listener: &TcpListener, shared: &Arc<Shared>) {
    for stream in listener.incoming() {
        if shared.stopping.load(Ordering::SeqCst) {
            break;
        }
        let Ok(stream) = stream else {
            continue;
        };
        let _ = stream.set_nodelay(true);
        let handle = stream.try_clone().ok();
        // The thread removes its entry when its connection ends, which needs this lock: the
        // entry is in place before that.
        let mut log = shared.log();
        let number = log.accepted;
        log.accepted += 1;
        let serving = Arc::clone(shared);
        let thread = thread::spawn(move || serve(stream, number, &serving));
        log.open.insert(number, (handle, thread));
    }
}

/// Reads the lines of connection `number` until it ends and answers each, once the connections
/// before it have ended, else none; then closes it.
fn serve(stream: TcpStream, number: usize, shared: &Shared) {
    let in_turn = shared.wait_turn(number);
    if let Ok(mut writer) = stream.try_clone() {
        let mut reader = BufReader::new(stream);
        let mut line = String::new();
        while let Ok(1..) = reader.read_line(&mut line) {
            let text = line.strip_suffix('\n').unwrap_or(&line).to_string();
            line.clear();
            let answer = if in_turn {
                shared.answer(&text)
            } else {
                Answer::Silent
            };
            // Logged before the answer leaves, so a client that has its answer finds the line.
            shared.log().lines.push((number, text));
            let reply = match answer {
                Answer::Line(text) => format!("{text}\n"),
                Answer::Silent => continue,
                Answer::Close => {
                    let _ = writer.shutdown(Shutdown::Both);
                    break;
                }
                Answer::Late(delay, text) => {
                    thread::sleep(delay);
                    format!("{text}\n")
                }
            };
            if writer.write_all(reply.as_bytes()).is_err() {
                break;
            }
        }
    }
    // Dropping the second handle closes the connection; dropping the thread's handle detaches
    // the thread, which ends here.
    let mut log = shared.log();
    log.ended += 1;
    log.open.remove(&number);
    drop(log);
    shared.ended.notify_all();
}

/// What the multimeter answered at the bench for each function, by the token of its reading:
/// `CONFigure?`, then the query of its range switch and the query of its rate, where it has them.
/// A reading of a script is in the unit the display uses on the range named here: mV for DC
/// voltage, as `7.50817322E+01 VDC` is 75 mV.
const FUNCTIONS: [(&str, &str, Option<&str>, Option<&str>); 8] = [
    (
        "VDC",
        "VOLT 1.00000000E-01,1.00000000E-06",
        Some("VOLTage:DC:RANGe:AUTO?"),
        Some("VOLTage:DC:NPLC?"),
    ),
    (
        "VAC",
        "VOLT:AC 1.00000000E-01,1.00000000E-06",
        Some("VOLTage:AC:RANGe:AUTO?"),
        None,
    ),
    (
        "ADC",
        "CURR 1.00000000E-04,1.00000000E-09",
        Some("CURRent:DC:RANGe:AUTO?"),
        Some("CURRent:DC:NPLC?"),
    ),
    (
        "AAC",
        "CURR:AC 1.00000000E-04,1.00000000E-09",
        Some("CURRent:AC:RANGe:AUTO?"),
        None,
    ),
    (
        "OHMS",
        "RES 1.00000000E+08,1.00000000E+03",
        Some("RESistance:RANGe:AUTO?"),
        Some("RESistance:NPLC?"),
    ),
    ("CONT", "CONT", None, None),
    (
        "CAP",
        "CAP 1.00000000E-06",
        Some("CAPacitance:RANGe:AUTO?"),
        None,
    ),
    ("FREQ", "FREQ", None, None),
];

/// The range switch's reply at the bench: auto range on.
const AUTO_RANGE: &str = "1";
/// The rate's reply at the bench: 20 power line cycles.
const NPLC: &str = "2.00000000E+01";

/// A multimeter as it answered at the bench: `*IDN?` gets `IDENTITY`, each `DATA:LAST?` the next
/// of `readings` (the last one again once they run out). `CONFigure?` answers for the function of
/// the reading served last while no `CONFigure?` has followed it, else for the reading served
/// next, as the multimeter answers before and after a reading; a token the bench did not see gets
/// itself. The query of a range switch and of a rate get the answers of the function of the last
/// `CONFigure?`. Anything else gets no answer.
pub(crate) fn session(
    readings: &'static [&'static str],
) -> impl FnMut(&str) -> Answer + Send + 'static {
    let mut served = 0;
    // Whether a `CONFigure?` came after the reading served last; so before the first.
    let mut followed = true;
    let mut token: Option<&'static str> = None;
    move |line| {
        let text = match line {
            "*IDN?" => IDENTITY,
            "DATA:LAST?" => {
                let Some(reading) = readings.get(served).or(readings.last()).copied() else {
                    return Answer::Silent;
                };
                served += 1;
                followed = false;
                reading
            }
            "CONFigure?" => {
                let index = if followed { served } else { served - 1 };
                followed = true;
                let reading = readings.get(index).or(readings.last()).copied();
                token = reading.and_then(|reading| reading.split_whitespace().nth(1));
                let Some(token) = token else {
                    return Answer::Silent;
                };
                match FUNCTIONS.iter().find(|row| row.0 == token) {
                    Some(&(_, configure, _, _)) => configure,
                    None => token,
                }
            }
            query => {
                let row = FUNCTIONS.iter().find(|row| Some(row.0) == token);
                match row {
                    Some(&(_, _, range, _)) if Some(query) == range => AUTO_RANGE,
                    Some(&(_, _, _, nplc)) if Some(query) == nplc => NPLC,
                    _ => return Answer::Silent,
                }
            }
        };
        Answer::Line(text.to_string())
    }
}

/// A function of the multimeter that `settable` keeps: its name in `FUNCtion "<name>"` and
/// `CONFigure:<name>`, which is also the node of its range and its rate; the word of its
/// `CONFigure?` reply; its reading at the bench with nothing on the leads; the range auto range
/// picks with nothing on the leads, none without a range; whether `CONFigure?` gives a second
/// number after the range; and whether it has a rate.
struct Mode {
    name: &'static str,
    word: &'static str,
    reading: &'static str,
    picked: Option<f64>,
    second: bool,
    rate: bool,
}

/// The eight functions `settable` takes, as the multimeter answered them at the bench.
const MODES: [Mode; 8] = [
    Mode {
        name: "VOLTage:DC",
        word: "VOLT",
        reading: "7.50817322E+01 VDC",
        picked: Some(0.1),
        second: true,
        rate: true,
    },
    Mode {
        name: "VOLTage:AC",
        word: "VOLT:AC",
        reading: "1.88689304E-01 VAC",
        picked: Some(0.1),
        second: true,
        rate: false,
    },
    Mode {
        name: "CURRent:DC",
        word: "CURR",
        reading: "-5.77004475E-03 ADC",
        picked: Some(1e-4),
        second: true,
        rate: true,
    },
    Mode {
        name: "CURRent:AC",
        word: "CURR:AC",
        reading: "1.11788700E-06 AAC",
        picked: Some(1e-4),
        second: true,
        rate: false,
    },
    Mode {
        name: "RESistance",
        word: "RES",
        reading: "9.90000000E+37 OHMS",
        picked: Some(1e8),
        second: true,
        rate: true,
    },
    Mode {
        name: "CONTinuity",
        word: "CONT",
        reading: "9.90000000E+37 CONT",
        picked: None,
        second: false,
        rate: false,
    },
    Mode {
        name: "CAPacitance",
        word: "CAP",
        reading: "1.60763339E-01 CAP",
        picked: Some(1e-6),
        second: false,
        rate: false,
    },
    Mode {
        name: "FREQuency",
        word: "FREQ",
        reading: "4.99962995E+01 FREQ",
        picked: None,
        second: false,
        rate: false,
    },
];

/// What `settable` keeps, by the index of each function in `MODES`.
struct Settable {
    function: usize,
    /// The range of each function with one, in its base unit.
    range: [f64; 8],
    auto_range: [bool; 8],
    /// The rate of each function with one, in power line cycles.
    nplc: [f64; 8],
    /// Whether a write was taken since the last `DATA:LAST?`.
    changed: bool,
}

impl Settable {
    /// DC voltage, every function on auto range and at 20 power line cycles.
    fn new() -> Self {
        Self {
            function: 0,
            range: MODES.map(|mode| mode.picked.unwrap_or(0.0)),
            auto_range: [true; 8],
            nplc: [20.0; 8],
            changed: false,
        }
    }

    fn answer(&mut self, line: &str) -> Answer {
        let mode = &MODES[self.function];
        let text = match line {
            "*IDN?" => IDENTITY.to_string(),
            "CONFigure?" => self.configuration(),
            "FUNCtion?" => format!("\"{}\"", mode.word),
            "DATA:LAST?" if std::mem::take(&mut self.changed) => {
                let token = mode.reading.split_whitespace().nth(1).unwrap_or_default();
                format!("9.90000000E+37 {token}")
            }
            "DATA:LAST?" => mode.reading.to_string(),
            _ => {
                if let Some(index) = line.strip_suffix(":RANGe:AUTO?").and_then(with_range) {
                    let on = self.auto_range[index];
                    return Answer::Line(if on { "1" } else { "0" }.to_string());
                }
                if let Some(index) = line.strip_suffix(":NPLC?").and_then(with_rate) {
                    return Answer::Line(super::demo::number(self.nplc[index]));
                }
                // A write gets no reply, taken or not.
                if self.write(line) {
                    self.changed = true;
                }
                return Answer::Silent;
            }
        };
        Answer::Line(text)
    }

    /// The `CONFigure?` reply: the word of the function and, where it has a range, the range and
    /// a second number, the power of ten at or above the range times 1E-05 at 20 power line
    /// cycles and 1E-03 at 0.4, as at the bench. 1E-04 at 5 is made up: 5 was not tried there.
    fn configuration(&self) -> String {
        let mode = &MODES[self.function];
        if mode.picked.is_none() {
            return mode.word.to_string();
        }
        let range = self.range[self.function];
        let number = super::demo::number;
        if !mode.second {
            return format!("{} {}", mode.word, number(range));
        }
        let near = |of: f64| (self.nplc[self.function] - of).abs() <= of * 1e-6;
        let shift = if near(0.4) {
            -3
        } else if near(5.0) {
            -4
        } else {
            -5
        };
        // The power of ten at or above the range: 750 gives 1000, 1E-04 itself.
        let log = range.log10();
        let power = if (log - log.round()).abs() < 1e-9 {
            log.round()
        } else {
            log.ceil()
        } as i32;
        let second = 10f64.powi(power + shift);
        format!("{} {},{}", mode.word, number(range), number(second))
    }

    /// Takes `line` if it is a write the multimeter took at the bench; whether it did. A range
    /// or a rate for a function without one is an unknown header, as is anything else.
    fn write(&mut self, line: &str) -> bool {
        if let Some(name) = line
            .strip_prefix("FUNCtion \"")
            .and_then(|rest| rest.strip_suffix('"'))
        {
            let Some(index) = MODES.iter().position(|mode| mode.name == name) else {
                return false;
            };
            self.function = index;
            return true;
        }
        if let Some(rest) = line.strip_prefix("CONFigure:") {
            return match rest.split_once(' ') {
                Some((name, range)) => {
                    let (Some(index), Some(range)) = (with_range(name), value(range)) else {
                        return false;
                    };
                    self.function = index;
                    self.range[index] = range;
                    self.auto_range[index] = false;
                    true
                }
                None => {
                    let Some(index) = MODES.iter().position(|mode| mode.name == rest) else {
                        return false;
                    };
                    self.function = index;
                    self.auto(index);
                    true
                }
            };
        }
        if let Some(index) = line.strip_suffix(":RANGe:AUTO ON").and_then(with_range) {
            self.auto(index);
            return true;
        }
        if let Some((node, range)) = line.split_once(":RANGe ") {
            let (Some(index), Some(range)) = (with_range(node), value(range)) else {
                return false;
            };
            self.range[index] = range;
            self.auto_range[index] = false;
            return true;
        }
        if let Some((node, nplc)) = line.split_once(":NPLC ") {
            let (Some(index), Some(nplc)) = (with_rate(node), value(nplc)) else {
                return false;
            };
            self.nplc[index] = nplc;
            return true;
        }
        false
    }

    /// Auto range on for the function at `index`, and the range it picks; nothing for a
    /// function without a range.
    fn auto(&mut self, index: usize) {
        if let Some(picked) = MODES[index].picked {
            self.range[index] = picked;
            self.auto_range[index] = true;
        }
    }
}

/// The index of the function whose node is `node` and that has a range.
fn with_range(node: &str) -> Option<usize> {
    MODES
        .iter()
        .position(|mode| mode.name == node && mode.picked.is_some())
}

/// The index of the function whose node is `node` and that has a rate.
fn with_rate(node: &str) -> Option<usize> {
    MODES.iter().position(|mode| mode.name == node && mode.rate)
}

/// A positive finite number, as a write carries it.
fn value(text: &str) -> Option<f64> {
    let value = text.parse::<f64>().ok()?;
    (value.is_finite() && value > 0.0).then_some(value)
}

/// A multimeter that keeps its settings and takes the writes it took at the bench: `FUNCtion
/// "<name>"` sets the function and keeps each function's range, auto range and rate;
/// `CONFigure:<name>` sets the function on auto range, `CONFigure:<name> <range>` on that range;
/// `<node>:RANGe:AUTO ON`, `<node>:RANGe <range>` and `<node>:NPLC <cycles>` set the function of
/// the node, whichever is measuring. It starts in DC voltage, each function on auto range at 20
/// power line cycles. `*IDN?` gets `IDENTITY`; `CONFigure?`, `FUNCtion?`, the range switches and
/// the rates get what is set; `DATA:LAST?` gets `9.90000000E+37` once after each write taken, else
/// the function's reading with nothing on the leads. Its tables are its own, not the model's, so
/// that it cannot agree with the code under test by construction. Anything else, `SYSTem:REMote`
/// among it, gets no answer and changes nothing.
pub(crate) fn settable() -> impl FnMut(&str) -> Answer + Send + 'static {
    let mut multimeter = Settable::new();
    move |line| multimeter.answer(line)
}

#[cfg(test)]
mod tests {
    use std::io::{BufRead, BufReader, Read, Write};
    use std::net::{Shutdown, TcpStream};

    use std::time::Duration;

    use super::{Answer, FakeMultimeter, IDENTITY, session, settable};

    #[test]
    fn the_fake_answers_from_its_script_and_logs_each_line() {
        let script = &[
            "7.50817322E+01 VDC",
            "-5.77004475E-03 ADC",
            "3.24718326E+01 VDC",
        ];
        let fake = FakeMultimeter::start(session(script));
        let mut stream = TcpStream::connect(("127.0.0.1", fake.port())).unwrap();
        let mut reader = BufReader::new(stream.try_clone().unwrap());
        let mut ask = |query: &str| {
            stream.write_all(format!("{query}\n").as_bytes()).unwrap();
            let mut line = String::new();
            reader.read_line(&mut line).unwrap();
            line
        };
        let volt = "VOLT 1.00000000E-01,1.00000000E-06\n";
        let current = "CURR 1.00000000E-04,1.00000000E-09\n";
        assert_eq!(ask("*IDN?"), format!("{IDENTITY}\n"));
        // A poll: the setup before the reading, the reading, the setup after it.
        assert_eq!(ask("CONFigure?"), volt);
        assert_eq!(ask("DATA:LAST?"), "7.50817322E+01 VDC\n");
        assert_eq!(ask("CONFigure?"), volt);
        assert_eq!(ask("VOLTage:DC:NPLC?"), "2.00000000E+01\n");
        // The next poll: the setup of the next reading's function.
        assert_eq!(ask("CONFigure?"), current);
        assert_eq!(ask("DATA:LAST?"), "-5.77004475E-03 ADC\n");
        assert_eq!(ask("CONFigure?"), current);
        assert_eq!(ask("CURRent:DC:RANGe:AUTO?"), "1\n");
        // Readings without a setup between them, and the last one again.
        assert_eq!(ask("DATA:LAST?"), "3.24718326E+01 VDC\n");
        assert_eq!(ask("DATA:LAST?"), "3.24718326E+01 VDC\n");
        assert_eq!(ask("CONFigure?"), volt);

        // A text the multimeter would not answer gets nothing: the connection ends without
        // another byte.
        stream.write_all(b"READ?\n").unwrap();
        stream.shutdown(Shutdown::Write).unwrap();
        let mut rest = Vec::new();
        reader.read_to_end(&mut rest).unwrap();
        assert_eq!(rest, b"");

        let read = [
            "*IDN?",
            "CONFigure?",
            "DATA:LAST?",
            "CONFigure?",
            "VOLTage:DC:NPLC?",
            "CONFigure?",
            "DATA:LAST?",
            "CONFigure?",
            "CURRent:DC:RANGe:AUTO?",
            "DATA:LAST?",
            "DATA:LAST?",
            "CONFigure?",
            "READ?",
        ];
        let expected: Vec<(usize, String)> =
            read.iter().map(|line| (0, line.to_string())).collect();
        assert_eq!(fake.lines(), expected);
        assert_eq!(fake.connections(), 1);

        // An answer that closes ends the connection at the first line.
        let closing = FakeMultimeter::start(|_| Answer::Close);
        let mut stream = TcpStream::connect(("127.0.0.1", closing.port())).unwrap();
        stream.write_all(b"*IDN?\n").unwrap();
        let mut rest = Vec::new();
        stream.read_to_end(&mut rest).unwrap();
        assert_eq!(rest, b"");
        assert_eq!(closing.lines(), [(0, "*IDN?".to_string())]);
    }

    /// A client of a fake on one connection, which keeps every line it wrote.
    struct Client {
        stream: TcpStream,
        reader: BufReader<TcpStream>,
        sent: Vec<String>,
    }

    impl Client {
        /// Connects to `fake`; a reply that does not come within 5 s fails the test instead of
        /// holding it.
        fn new(fake: &FakeMultimeter) -> Self {
            let stream = TcpStream::connect(("127.0.0.1", fake.port())).unwrap();
            stream
                .set_read_timeout(Some(Duration::from_secs(5)))
                .unwrap();
            let reader = BufReader::new(stream.try_clone().unwrap());
            Self {
                stream,
                reader,
                sent: Vec::new(),
            }
        }

        /// Writes `line` and reads no reply.
        fn tell(&mut self, line: &str) {
            self.stream
                .write_all(format!("{line}\n").as_bytes())
                .unwrap();
            self.sent.push(line.to_string());
        }

        /// Writes `query` and reads one line, without its `\n`.
        fn ask(&mut self, query: &str) -> String {
            self.tell(query);
            let mut line = String::new();
            self.reader.read_line(&mut line).unwrap();
            line.strip_suffix('\n').unwrap_or(&line).to_string()
        }

        /// Shuts its writing half and reads what comes until the fake closes the connection.
        fn rest(&mut self) -> Vec<u8> {
            self.stream.shutdown(Shutdown::Write).unwrap();
            let mut rest = Vec::new();
            self.reader.read_to_end(&mut rest).unwrap();
            rest
        }
    }

    #[test]
    fn the_settable_fake_takes_the_writes_captured_from_dm858() {
        let fake = FakeMultimeter::start(settable());
        let mut meter = Client::new(&fake);
        // The steps of bench run 7 and the multimeter's replies.
        let volt = "VOLT 1.00000000E-01,1.00000000E-06";
        assert_eq!(meter.ask("CONFigure?"), volt);
        assert_eq!(meter.ask("DATA:LAST?"), "7.50817322E+01 VDC");
        meter.tell("CONFigure:VOLTage:DC 10");
        assert_eq!(
            meter.ask("CONFigure?"),
            "VOLT 1.00000000E+01,1.00000000E-04"
        );
        // The first reading after a change has no value.
        assert_eq!(meter.ask("DATA:LAST?"), "9.90000000E+37 VDC");
        assert_eq!(meter.ask("DATA:LAST?"), "7.50817322E+01 VDC");
        meter.tell("VOLTage:DC:RANGe:AUTO ON");
        assert_eq!(meter.ask("VOLTage:DC:RANGe:AUTO?"), "1");
        assert_eq!(meter.ask("CONFigure?"), volt);
        meter.tell("CONFigure:RESistance");
        assert_eq!(meter.ask("FUNCtion?"), "\"RES\"");
        assert_eq!(meter.ask("CONFigure?"), "RES 1.00000000E+08,1.00000000E+03");
        // Open leads: no value, after the change and after it.
        assert_eq!(meter.ask("DATA:LAST?"), "9.90000000E+37 OHMS");
        assert_eq!(meter.ask("DATA:LAST?"), "9.90000000E+37 OHMS");
        meter.tell("FUNCtion \"VOLTage:DC\"");
        assert_eq!(meter.ask("FUNCtion?"), "\"VOLT\"");
        assert_eq!(meter.ask("VOLTage:DC:RANGe:AUTO?"), "1");
        meter.tell("VOLTage:DC:NPLC 0.4");
        assert_eq!(meter.ask("VOLTage:DC:NPLC?"), "4.00000000E-01");
        assert_eq!(
            meter.ask("CONFigure?"),
            "VOLT 1.00000000E-01,1.00000000E-04"
        );
        meter.tell("VOLTage:DC:NPLC 20");
        assert_eq!(meter.ask("CONFigure?"), volt);
        meter.tell("CONFigure:VOLTage:DC 1");
        assert_eq!(
            meter.ask("CONFigure?"),
            "VOLT 1.00000000E+00,1.00000000E-05"
        );
        meter.tell("SYSTem:REMote");
        assert_eq!(
            meter.ask("CONFigure?"),
            "VOLT 1.00000000E+00,1.00000000E-05"
        );

        // `FUNCtion` keeps the range of each function.
        meter.tell("VOLTage:DC:RANGe 10");
        meter.tell("FUNCtion \"RESistance\"");
        meter.tell("FUNCtion \"VOLTage:DC\"");
        assert_eq!(
            meter.ask("CONFigure?"),
            "VOLT 1.00000000E+01,1.00000000E-04"
        );
        assert_eq!(meter.ask("VOLTage:DC:RANGe:AUTO?"), "0");

        // An unknown header gets nothing: the connection ends without another byte.
        meter.tell("READ?");
        assert_eq!(meter.rest(), b"");

        let expected: Vec<(usize, String)> = meter.sent.into_iter().map(|line| (0, line)).collect();
        assert_eq!(fake.lines(), expected);
        assert_eq!(fake.connections(), 1);
    }
}
