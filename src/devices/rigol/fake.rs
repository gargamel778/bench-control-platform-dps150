//! A fake DHO924S on a local TCP port, for tests: it takes every connection, numbers it, logs
//! each line it reads and answers the line with the function it was started with.
//! `demo_answer` answers with the values of the demo snapshot.

use std::collections::HashMap;
use std::io::{BufRead, BufReader, Write};
use std::net::{Shutdown, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

/// How long `FakeScope::lines` waits for connections that are still open.
const SETTLE: Duration = Duration::from_secs(5);

/// The fake's answer to one line.
pub(crate) enum Answer {
    /// A line of text; the fake adds the `\n`.
    Line(String),
    /// A binary block as the scope sends it: `#9`, the length in nine digits, the bytes and `\n`.
    Block(Vec<u8>),
    /// No answer, as to a command.
    Silent,
}

/// A server on `127.0.0.1` that serves every connection on a thread of its own until it is
/// dropped.
pub(crate) struct FakeScope {
    port: u16,
    shared: Arc<Shared>,
    acceptor: Option<JoinHandle<()>>,
}

struct Shared {
    log: Mutex<Log>,
    /// Signalled when a connection ends.
    ended: Condvar,
    stopping: AtomicBool,
}

#[derive(Default)]
struct Log {
    lines: Vec<(usize, String)>,
    accepted: Vec<Instant>,
    /// Connections that ended: their client closed them, or a read or a write failed.
    ended: usize,
    /// The connections that have not ended, by number: a second handle on each, to end it when
    /// the fake is dropped, and its thread.
    open: HashMap<usize, (Option<TcpStream>, JoinHandle<()>)>,
}

impl Shared {
    fn log(&self) -> MutexGuard<'_, Log> {
        self.log.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl FakeScope {
    /// Listens on a free port of `127.0.0.1`; `answer` gives the answer to each line.
    pub(crate) fn start(answer: fn(&str) -> Answer) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").expect("the fake scope gets a local port");
        let port = listener
            .local_addr()
            .expect("a bound listener has an address")
            .port();
        let shared = Arc::new(Shared {
            log: Mutex::default(),
            ended: Condvar::new(),
            stopping: AtomicBool::new(false),
        });
        let acceptor = {
            let shared = Arc::clone(&shared);
            thread::spawn(move || accept(&listener, answer, &shared))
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
    /// before a close is missing.
    pub(crate) fn lines(&self) -> Vec<(usize, String)> {
        let deadline = Instant::now() + SETTLE;
        let mut log = self.shared.log();
        while log.ended < log.accepted.len() {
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
        log.lines.clone()
    }

    /// When the fake took each connection, by connection number.
    pub(crate) fn accepted(&self) -> Vec<Instant> {
        self.shared.log().accepted.clone()
    }
}

impl Drop for FakeScope {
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
fn accept(listener: &TcpListener, answer: fn(&str) -> Answer, shared: &Arc<Shared>) {
    for stream in listener.incoming() {
        let at = Instant::now();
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
        let number = log.accepted.len();
        log.accepted.push(at);
        let serving = Arc::clone(shared);
        let thread = thread::spawn(move || serve(stream, number, answer, &serving));
        log.open.insert(number, (handle, thread));
    }
}

/// Reads the lines of connection `number` until it ends and answers each; then closes it.
fn serve(stream: TcpStream, number: usize, answer: fn(&str) -> Answer, shared: &Shared) {
    if let Ok(mut writer) = stream.try_clone() {
        let mut reader = BufReader::new(stream);
        let mut line = String::new();
        while let Ok(1..) = reader.read_line(&mut line) {
            let text = line.strip_suffix('\n').unwrap_or(&line).to_string();
            line.clear();
            let reply = answer(&text);
            // Logged before the answer leaves, so a client that has its answer finds the line.
            shared.log().lines.push((number, text));
            if send(&mut writer, reply).is_err() {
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

fn send(writer: &mut TcpStream, answer: Answer) -> std::io::Result<()> {
    let bytes = match answer {
        Answer::Line(text) => format!("{text}\n").into_bytes(),
        Answer::Block(data) => {
            let mut bytes = format!("#9{:09}", data.len()).into_bytes();
            bytes.extend_from_slice(&data);
            bytes.push(b'\n');
            bytes
        }
        Answer::Silent => return Ok(()),
    };
    writer.write_all(&bytes)
}

/// The answers of a DHO924S that shows the demo snapshot (`demo::snapshot()` of this folder):
/// running, normal acquisition, 10k points at 5 MSa/s, averages 2, 200 us/div, CH1 and CH2 on
/// at 1 V/div (CH1 at 0 V, CH2 at -3.7 V with the 20 MHz limit), DC, probe 10x, not inverted,
/// CH3 and CH4 off, the edge trigger on CH1 at 1.65 V, auto, rising, and the four default
/// measurements of CH1. The waveform is a 1000-point screen record; the screenshot a 2 x 2 PNG.
/// A command, and a query the scope of the demo would not get, has no answer.
pub(crate) fn demo_answer(line: &str) -> Answer {
    let text = match line {
        "*IDN?" => "RIGOL TECHNOLOGIES,DHO924S,DHO9S254400123,00.01.04",
        ":TRIGger:STATus?" => "RUN",
        ":ACQuire:TYPE?" => "NORM",
        ":ACQuire:MDEPth?" => "1.000E+4",
        ":ACQuire:SRATe?" => "5.000000E+06",
        ":ACQuire:AVERages?" => "2",
        ":TIMebase:MAIN:SCALe?" => "2.000000E-04",
        ":TIMebase:MAIN:OFFSet?" => "0.000000E+00",
        ":CHANnel1:DISPlay?" | ":CHANnel2:DISPlay?" => "1",
        ":CHANnel3:DISPlay?" | ":CHANnel4:DISPlay?" => "0",
        ":CHANnel1:SCALe?" | ":CHANnel2:SCALe?" => "1.000000E+00",
        ":CHANnel1:OFFSet?" => "0.000000E+00",
        ":CHANnel2:OFFSet?" => "-3.700000E+00",
        ":CHANnel1:COUPling?" | ":CHANnel2:COUPling?" => "DC",
        ":CHANnel1:PROBe?" | ":CHANnel2:PROBe?" => "1.000000E+01",
        ":CHANnel1:BWLimit?" => "OFF",
        ":CHANnel2:BWLimit?" => "20M",
        ":CHANnel1:INVert?" | ":CHANnel2:INVert?" => "0",
        ":TRIGger:EDGe:SOURce?" => "CHAN1",
        ":TRIGger:EDGe:LEVel?" => "1.650000E+00",
        ":TRIGger:SWEep?" => "AUTO",
        ":TRIGger:EDGe:SLOPe?" => "POS",
        ":MEASure:ITEM? FREQuency,CHANnel1" => "1.000000E+03",
        ":MEASure:ITEM? VPP,CHANnel1" => "3.360000E+00",
        ":MEASure:ITEM? VRMS,CHANnel1" => "2.330000E+00",
        // A ratio, as the scope answers +Duty; the driver shows it as 50 %.
        ":MEASure:ITEM? PDUTy,CHANnel1" => "5.000000E-01",
        ":WAVeform:POINts?" => "1000",
        ":WAVeform:PREamble?" => "0,0,1000,1,5.000000E-4,-5.000000E-1,0.000000,3.4133E-03,0,128",
        ":WAVeform:DATA?" => return Answer::Block(vec![128; 1000]),
        ":DISPlay:DATA? PNG" => return Answer::Block(screenshot()),
        _ => return Answer::Silent,
    };
    Answer::Line(text.to_string())
}

/// A 2 x 2 grey PNG.
fn screenshot() -> Vec<u8> {
    let image = image::GrayImage::from_raw(2, 2, vec![0, 85, 170, 255]).expect("four pixels");
    let mut png = Vec::new();
    image
        .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
        .expect("a PNG encodes into memory");
    png
}

#[cfg(test)]
mod tests {
    use std::io::{BufRead, BufReader, Read, Write};
    use std::net::{Shutdown, TcpStream};

    use super::{Answer, FakeScope, demo_answer};

    #[test]
    fn the_fake_scope_answers_every_connection_and_logs_each_line() {
        let fake = FakeScope::start(demo_answer);
        let mut first = TcpStream::connect(("127.0.0.1", fake.port())).unwrap();
        let mut second = TcpStream::connect(("127.0.0.1", fake.port())).unwrap();

        // A query gets its line.
        first.write_all(b"*IDN?\n").unwrap();
        let mut reader = BufReader::new(first.try_clone().unwrap());
        let mut identity = String::new();
        reader.read_line(&mut identity).unwrap();
        assert_eq!(
            identity,
            "RIGOL TECHNOLOGIES,DHO924S,DHO9S254400123,00.01.04\n"
        );

        // A block query gets its block, while the first connection is still open.
        second.write_all(b":DISPlay:DATA? PNG\n").unwrap();
        let Answer::Block(png) = demo_answer(":DISPlay:DATA? PNG") else {
            panic!("the screenshot query has no block");
        };
        let mut block = vec![0; 11 + png.len() + 1];
        second.read_exact(&mut block).unwrap();
        assert_eq!(&block[..11], format!("#9{:09}", png.len()).as_bytes());
        assert_eq!(&block[11..11 + png.len()], &png[..]);
        assert_eq!(block.last(), Some(&b'\n'));
        let image = image::load_from_memory_with_format(&png, image::ImageFormat::Png).unwrap();
        assert_eq!((image.width(), image.height()), (2, 2));

        // A command gets nothing: the connection ends without another byte.
        first.write_all(b":RUN\n").unwrap();
        first.shutdown(Shutdown::Write).unwrap();
        let mut rest = Vec::new();
        reader.read_to_end(&mut rest).unwrap();
        assert_eq!(rest, b"");
        second.shutdown(Shutdown::Write).unwrap();
        second.read_to_end(&mut rest).unwrap();
        assert_eq!(rest, b"");

        assert_eq!(
            fake.lines(),
            [
                (0, "*IDN?".to_string()),
                (1, ":DISPlay:DATA? PNG".to_string()),
                (0, ":RUN".to_string()),
            ]
        );
        assert_eq!(fake.accepted().len(), 2);
    }
}
