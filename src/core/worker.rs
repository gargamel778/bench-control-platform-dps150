//! The app's end of a worker thread, the same for every kind of worker: commands go out on one
//! channel, events come back on another, and dropping the handle stops the thread.

use std::thread::{self, JoinHandle};

use crossbeam_channel::{Receiver, Sender, unbounded};

/// A worker's commands: `SHUTDOWN` ends the worker, and the handle sends it when it is dropped.
pub trait Shutdown: Send + 'static {
    const SHUTDOWN: Self;
}

/// The app's end of a worker: commands `C` go out, events `E` come back.
pub struct WorkerHandle<C: Shutdown, E> {
    sender: Sender<C>,
    receiver: Receiver<E>,
    join: Option<JoinHandle<()>>,
    idle: bool,
}

impl<C: Shutdown, E: Send + 'static> WorkerHandle<C, E> {
    /// Starts a thread that runs `body` with the commands and the sender of the events.
    pub fn start(body: impl FnOnce(Receiver<C>, Sender<E>) + Send + 'static) -> Self {
        let (command_tx, command_rx) = unbounded();
        let (event_tx, event_rx) = unbounded();
        let join = thread::spawn(move || body(command_rx, event_tx));
        Self {
            sender: command_tx,
            receiver: event_rx,
            join: Some(join),
            idle: false,
        }
    }

    /// A handle without a worker thread: commands go nowhere and no event
    /// ever arrives. Demo mode uses it, so nothing there reaches an instrument.
    pub fn idle() -> Self {
        let (command_tx, _) = unbounded();
        let (_, event_rx) = unbounded();
        Self {
            sender: command_tx,
            receiver: event_rx,
            join: None,
            idle: true,
        }
    }

    /// No worker either, but the commands can be read and events delivered
    /// the way a worker does; not idle. For tests.
    #[cfg(test)]
    pub fn probe() -> (Self, Receiver<C>, Sender<E>) {
        let (command_tx, command_rx) = unbounded();
        let (event_tx, event_rx) = unbounded();
        let handle = Self {
            sender: command_tx,
            receiver: event_rx,
            join: None,
            idle: false,
        };
        (handle, command_rx, event_tx)
    }

    /// No worker thread behind this handle: commands go nowhere and no answer comes.
    pub fn is_idle(&self) -> bool {
        self.idle
    }

    /// Sends `command` to the worker; a worker that is gone does not get it.
    pub fn send(&self, command: C) {
        let _ = self.sender.send(command);
    }

    /// The receiver of the worker's events, which the instrument drains every frame.
    pub fn receiver(&self) -> &Receiver<E> {
        &self.receiver
    }
}

impl<C: Shutdown, E> Drop for WorkerHandle<C, E> {
    /// Sends `SHUTDOWN` and waits for the thread to end.
    fn drop(&mut self) {
        let _ = self.sender.send(C::SHUTDOWN);
        if let Some(join) = self.join.take() {
            let _ = join.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};
    use std::thread;
    use std::time::Duration;

    use crossbeam_channel::TryRecvError;

    use super::{Shutdown, WorkerHandle};

    /// What the test's workers are asked.
    #[derive(Debug, Clone, PartialEq)]
    enum Command {
        Double(u32),
        Shutdown,
    }

    impl Shutdown for Command {
        const SHUTDOWN: Self = Self::Shutdown;
    }

    /// How long a test waits for an event of its worker.
    const WAIT: Duration = Duration::from_secs(5);

    #[test]
    fn a_started_worker_gets_the_commands_and_its_events_arrive() {
        let handle: WorkerHandle<Command, u32> = WorkerHandle::start(|commands, events| {
            for command in commands {
                match command {
                    Command::Double(value) => events.send(2 * value).unwrap(),
                    Command::Shutdown => break,
                }
            }
        });
        assert!(!handle.is_idle());
        handle.send(Command::Double(1));
        handle.send(Command::Double(21));
        assert_eq!(handle.receiver().recv_timeout(WAIT), Ok(2));
        assert_eq!(handle.receiver().recv_timeout(WAIT), Ok(42));
    }

    #[test]
    fn dropping_the_handle_sends_shutdown_and_joins() {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let handle: WorkerHandle<Command, ()> = WorkerHandle::start({
            let seen = Arc::clone(&seen);
            move |commands, _| {
                for command in commands {
                    let last = command == Command::Shutdown;
                    seen.lock().unwrap().push(format!("{command:?}"));
                    if last {
                        break;
                    }
                }
                // Still busy when the drop starts: the drop waits for it.
                thread::sleep(Duration::from_millis(50));
                seen.lock().unwrap().push("returned".to_string());
            }
        });
        handle.send(Command::Double(7));
        drop(handle);
        assert_eq!(*seen.lock().unwrap(), ["Double(7)", "Shutdown", "returned"]);
    }

    #[test]
    fn the_idle_handle_has_no_worker_and_drops_commands() {
        let idle: WorkerHandle<Command, u32> = WorkerHandle::idle();
        assert!(idle.is_idle());
        idle.send(Command::Double(1));
        // Nobody holds the other end of the event channel: nothing ever arrives.
        assert_eq!(idle.receiver().try_recv(), Err(TryRecvError::Disconnected));
        // No thread to join: the drop returns at once.
        drop(idle);
    }

    #[test]
    fn the_probe_records_commands_and_delivers_events() {
        let (probe, commands, events) = WorkerHandle::<Command, u32>::probe();
        // Not idle: the shell treats it as a handle with a worker.
        assert!(!probe.is_idle());
        probe.send(Command::Double(3));
        assert_eq!(commands.try_recv(), Ok(Command::Double(3)));
        assert_eq!(probe.receiver().try_recv(), Err(TryRecvError::Empty));
        events.send(5).unwrap();
        assert_eq!(probe.receiver().try_recv(), Ok(5));
        // No thread to join; the drop's Shutdown reaches the test's end.
        drop(probe);
        assert_eq!(commands.try_recv(), Ok(Command::Shutdown));
    }
}
