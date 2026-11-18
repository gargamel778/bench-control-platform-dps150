//! A fake DM858 on a local TCP port, for tests: it takes every connection, numbers it, logs each
//! line it reads and answers the line with the function it was started with, which keeps its state
//! from one line to the next. It serves one client at a time, and its log waits for every
//! connection to end, so that a test fails when a connection is left open. `session` answers as
//! the multimeter answered at the bench, each number in the unit its display uses on the range.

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

#[cfg(test)]
mod tests {
    use std::io::{BufRead, BufReader, Read, Write};
    use std::net::{Shutdown, TcpStream};

    use super::{Answer, FakeMultimeter, IDENTITY, session};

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
}
