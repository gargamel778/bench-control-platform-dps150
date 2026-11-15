#[cfg(test)]
mod tests {
    use crate::devices::fnirsi::fake::{device_frame, fake_device};
    use crate::devices::fnirsi::model::{MemoryPreset, sample_dump_bytes};

    /// The frames of `ips3608_frames_are_pinned`, as today's driver sends them
    /// (pasted from its first run, checked against the registers of `driver.rs`
    /// and the codec of `src/protocol/fnirsi.rs`).
    pub(super) const IPS3608_FRAMES: &[u8] = &[
        // Connect: open the session, read the model, then the snapshot
        0xF1, 0xC1, 0x00, 0x01, 0x01, 0x02, // open session
        0xF1, 0xA1, 0xDE, 0x01, 0x00, 0xDF, // read model
        0xF1, 0xA1, 0xFF, 0x01, 0x00, 0x00, // read state dump
        // SetVoltage(5.1), then the snapshot
        0xF1, 0xB1, 0xC1, 0x04, 0x33, 0x33, 0xA3, 0x40, 0x0E, // write voltage setpoint 5.1
        0xF1, 0xA1, 0xFF, 0x01, 0x00, 0x00, // read state dump
        // RecallPreset(M3): the snapshot, set V and I, then the snapshot
        0xF1, 0xA1, 0xFF, 0x01, 0x00, 0x00, // read state dump
        0xF1, 0xB1, 0xC1, 0x04, 0x00, 0x00, 0x10, 0x41, 0x16, // write voltage setpoint 9.0
        0xF1, 0xB1, 0xC2, 0x04, 0x00, 0x00, 0x00, 0x40, 0x06, // write current setpoint 2.0
        0xF1, 0xA1, 0xFF, 0x01, 0x00, 0x00, // read state dump
        // SavePreset(M4, 12.0 V / 2.0 A), then the snapshot
        0xF1, 0xB1, 0xCB, 0x04, 0x00, 0x00, 0x40, 0x41, 0x50, // write M4 voltage 12.0
        0xF1, 0xB1, 0xCC, 0x04, 0x00, 0x00, 0x00, 0x40, 0x10, // write M4 current 2.0
        0xF1, 0xA1, 0xFF, 0x01, 0x00, 0x00, // read state dump
        // Disconnect: dropping the driver closes the session
        0xF1, 0xC1, 0x00, 0x01, 0x00, 0x01, // close session
    ];

    /// What the fake IPS3608 answers, in order: the model for `open_session`,
    /// then five state dumps, one per `read_snapshot` of the pinned sequence.
    /// The captured dump holds 5.0 V / 1.0 A in every slot; M3 here holds
    /// 9.0 V / 2.0 A, so the recall shows which slot it read.
    pub(super) fn replies() -> Vec<u8> {
        let mut dump = sample_dump_bytes();
        // M3 at 28 + 2 * 8 (`DUMP_PRESETS` in model.rs): voltage, then current.
        dump[44..48].copy_from_slice(&9.0_f32.to_le_bytes());
        dump[48..52].copy_from_slice(&2.0_f32.to_le_bytes());
        let mut replies = device_frame(0xDE, b"IPS3608");
        for _ in 0..5 {
            replies.extend(device_frame(0xFF, &dump));
        }
        replies
    }

    /// The driver calls of today's worker (`runtime.rs`), in its order:
    /// Connect (193-222: `FnirsiIps3608::connect` opens the session, then one
    /// snapshot), SetVoltage (248-251) with the read-back of `with_device`
    /// (296-327), RecallPreset (279-289: the preset comes from a snapshot) and
    /// SavePreset (268-278), each with its read-back, then Disconnect
    /// (223-230), which drops the driver and so closes the session.
    #[test]
    fn ips3608_frames_are_pinned() {
        let (mut device, written) = fake_device(replies());

        device.open_session().unwrap();
        device.read_snapshot().unwrap();
        device.set_voltage_setpoint(5.1).unwrap();
        device.read_snapshot().unwrap();
        let recalled = device.read_snapshot().unwrap().presets[2];
        device.set_voltage_setpoint(recalled.voltage).unwrap();
        device.set_current_setpoint(recalled.current).unwrap();
        device.read_snapshot().unwrap();
        let store = MemoryPreset {
            voltage: 12.0,
            current: 2.0,
        };
        device.set_preset(3, &store).unwrap();
        device.read_snapshot().unwrap();
        drop(device);

        println!("{:02X?}", *written.borrow());
        assert_eq!(*written.borrow(), IPS3608_FRAMES);
    }
}
