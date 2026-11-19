pub mod demo;
pub mod driver;
pub mod model;
pub mod supply;

pub use supply::{INFO, connect};

use super::{DeviceEntry, Kind, Legacy, Source, Status, SupplyEntry};

/// The FNIRSI IPS3608 in the device list.
pub const ENTRY: DeviceEntry = DeviceEntry {
    id: "fnirsi-ips3608",
    name: "IPS3608",
    maker: "FNIRSI",
    kind: Kind::Supply(SupplyEntry {
        info: &INFO,
        source: Source::Driver {
            connect,
            demo: demo::demo,
            revision: 1,
        },
    }),
    transport: "USB CDC serial, FNIRSI binary protocol",
    status: Status::Verified,
    legacy: Some(Legacy {
        tabs: &["Fnirsi"],
        alias: "fnirsi",
        keys: &[("port", "fnirsi_port"), ("timeout_ms", "fnirsi_timeout_ms")],
    }),
};

/// A stand-in for the IPS3608's serial port, shared by the tests of the folder.
#[cfg(test)]
pub(crate) mod fake {
    use std::collections::VecDeque;
    use std::io::{ErrorKind, Read, Write};
    use std::sync::{Arc, Mutex, MutexGuard};
    use std::time::Duration;

    use crate::devices::fnirsi::driver::FnirsiIps3608;
    use crate::protocol::fnirsi::{DEVICE_HEADER, TYPE_READ, checksum};

    /// Serves pre-recorded device bytes and records everything written. Each write also moves
    /// the next of `answers`, if any, behind `incoming`: a reply that arrives only after its
    /// request.
    pub(crate) struct FakePort {
        pub(crate) incoming: VecDeque<u8>,
        pub(crate) answers: VecDeque<Vec<u8>>,
        pub(crate) written: Written,
    }

    /// The bytes written to a `FakePort`, readable by the test that made it.
    /// `Send`, so a driver over a `FakePort` can move to another thread.
    #[derive(Clone, Default)]
    pub(crate) struct Written(Arc<Mutex<Vec<u8>>>);

    impl Written {
        pub(crate) fn lock(&self) -> MutexGuard<'_, Vec<u8>> {
            self.0.lock().unwrap()
        }
    }

    impl Read for FakePort {
        fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
            if self.incoming.is_empty() {
                return Err(ErrorKind::TimedOut.into());
            }
            let count = buf.len().min(self.incoming.len());
            for (slot, byte) in buf.iter_mut().zip(self.incoming.drain(..count)) {
                *slot = byte;
            }
            Ok(count)
        }
    }

    impl Write for FakePort {
        fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
            self.written.lock().extend_from_slice(buf);
            if let Some(answer) = self.answers.pop_front() {
                self.incoming.extend(answer);
            }
            Ok(buf.len())
        }

        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    pub(crate) fn device_frame(register: u8, data: &[u8]) -> Vec<u8> {
        let mut frame = vec![DEVICE_HEADER, TYPE_READ, register, data.len() as u8];
        frame.extend_from_slice(data);
        frame.push(checksum(register, data));
        frame
    }

    pub(crate) fn fake_device(incoming: Vec<u8>) -> (FnirsiIps3608<FakePort>, Written) {
        let written = Written::default();
        let port = FakePort {
            incoming: incoming.into(),
            answers: VecDeque::new(),
            written: written.clone(),
        };
        (FnirsiIps3608::new(port, Duration::from_millis(50)), written)
    }
}
