//! Keyboard shortcuts of the oscilloscope page, and their hints in the status bar.

use eframe::egui::{self, Context};

use super::instrument::ScopeInstrument;
use super::toolbar::toggle_run_stop;

/// Keyboard shortcuts of the oscilloscope page.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Shortcut {
    RunStop,
    Single,
    ForceTrigger,
    RefreshWaveform,
    ToggleChannel(u8),
    DisarmCursor,
}

const KEYS: [(egui::Key, Shortcut); 9] = [
    (egui::Key::Space, Shortcut::RunStop),
    (egui::Key::S, Shortcut::Single),
    (egui::Key::F, Shortcut::ForceTrigger),
    (egui::Key::R, Shortcut::RefreshWaveform),
    (egui::Key::Num1, Shortcut::ToggleChannel(1)),
    (egui::Key::Num2, Shortcut::ToggleChannel(2)),
    (egui::Key::Num3, Shortcut::ToggleChannel(3)),
    (egui::Key::Num4, Shortcut::ToggleChannel(4)),
    (egui::Key::Escape, Shortcut::DisarmCursor),
];

/// Shortcuts pressed this frame. Nothing fires while a widget has keyboard
/// focus: a focused text field takes the keys as text, and a button focused
/// with Tab would also click on Space.
fn pressed_shortcuts(ctx: &Context) -> Vec<Shortcut> {
    if ctx.wants_keyboard_input() {
        return Vec::new();
    }
    ctx.input(|input| {
        input
            .events
            .iter()
            .filter_map(|event| match event {
                // Repeats are ignored so holding Space doesn't toggle Run/Stop.
                egui::Event::Key {
                    key,
                    pressed: true,
                    repeat: false,
                    modifiers,
                    ..
                } if modifiers.is_none() => KEYS
                    .iter()
                    .find(|(shortcut_key, _)| shortcut_key == key)
                    .map(|(_, shortcut)| *shortcut),
                _ => None,
            })
            .collect()
    })
}

/// The shortcuts of the oscilloscope page in the status bar, as `handle_shortcuts` handles
/// them: the key and what it does.
pub(crate) const SHORTCUTS: [(&str, &str); 6] = [
    ("Space", "Run/Stop"),
    ("S", "Single"),
    ("F", "Force"),
    ("R", "Refresh"),
    ("1-4", "Channels"),
    ("Esc", "Disarm cursor"),
];

/// Run the scope page shortcuts. Scope commands only fire while connected,
/// like their buttons.
pub(crate) fn handle_shortcuts(inst: &mut ScopeInstrument, ctx: &Context) {
    let connected = inst.connection.is_connected();
    for shortcut in pressed_shortcuts(ctx) {
        match shortcut {
            Shortcut::RunStop if connected => toggle_run_stop(inst),
            Shortcut::Single if connected => inst.single(),
            Shortcut::ForceTrigger if connected => inst.force_trigger(),
            Shortcut::RefreshWaveform if connected => inst.refresh_waveform(),
            Shortcut::ToggleChannel(channel) => {
                let visible = inst.is_waveform_channel_visible(channel);
                inst.set_waveform_channel_visible(channel, !visible);
            }
            Shortcut::DisarmCursor => inst.set_waveform_cursor_target(None),
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use eframe::egui::TextEdit;

    use super::*;

    fn key_press(key: egui::Key, modifiers: egui::Modifiers) -> egui::Event {
        egui::Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers,
        }
    }

    /// Shortcuts seen in the last of these frames of input events.
    /// `with_text_field` shows a text field that holds keyboard focus.
    fn shortcuts_for(frames: Vec<Vec<egui::Event>>, with_text_field: bool) -> Vec<Shortcut> {
        let ctx = Context::default();
        let mut text = String::new();
        let mut frame = |events: Vec<egui::Event>| {
            let mut found = Vec::new();
            let input = egui::RawInput {
                events,
                ..Default::default()
            };
            let _ = ctx.run(input, |ctx| {
                found = pressed_shortcuts(ctx);
                egui::CentralPanel::default().show(ctx, |ui| {
                    if with_text_field {
                        ui.add(TextEdit::singleline(&mut text)).request_focus();
                    }
                });
            });
            found
        };
        // Focus requested in the first frame applies from the next one.
        let mut found = frame(Vec::new());
        for events in frames {
            found = frame(events);
        }
        found
    }

    #[test]
    fn keys_map_to_shortcuts() {
        let none = egui::Modifiers::NONE;
        let events = KEYS.iter().map(|(key, _)| key_press(*key, none)).collect();
        let expected: Vec<_> = KEYS.iter().map(|(_, shortcut)| *shortcut).collect();
        assert_eq!(shortcuts_for(vec![events], false), expected);
    }

    #[test]
    fn shortcuts_ignore_text_fields_modifiers_and_repeats() {
        let none = egui::Modifiers::NONE;
        let s = key_press(egui::Key::S, none);
        assert!(shortcuts_for(vec![vec![s.clone()]], true).is_empty());
        let command_s = key_press(egui::Key::S, egui::Modifiers::COMMAND);
        assert!(shortcuts_for(vec![vec![command_s]], false).is_empty());
        // A second press without release is a key repeat.
        let space = key_press(egui::Key::Space, none);
        assert!(shortcuts_for(vec![vec![space.clone()], vec![space]], false).is_empty());
    }
}
