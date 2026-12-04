//! Look of the new interface: the Graphite color tokens, the font families
//! and the egui style built from them. Widgets take every color and font
//! from here, so a second skin would be a second `Palette`.

use std::sync::Arc;

use eframe::egui::epaint::text::{FontInsert, FontPriority};
use eframe::egui::{
    self, Color32, Context, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Stroke,
    Style, TextStyle, Visuals,
};

/// Color tokens of a skin. Green, amber and red mean state only; the accent
/// only marks selection. Plots use their own dark tokens in every skin.
// A skin defines every token, whether a page reads it or not: a token without a reader does not
// fail the build.
#[allow(dead_code)]
pub struct Palette {
    /// Window base, tab bar, status bar.
    pub bg0: Color32,
    /// Panels.
    pub bg1: Color32,
    /// Controls.
    pub bg2: Color32,
    /// Tracks, hovered controls.
    pub bg3: Color32,
    /// Switch tracks, inactive lamps.
    pub bg4: Color32,
    /// Borders.
    pub line: Color32,
    /// Separators between rows.
    pub line2: Color32,
    pub text: Color32,
    pub text2: Color32,
    /// Labels.
    pub text3: Color32,
    pub accent: Color32,
    /// Text on an accent fill.
    pub accent_ink: Color32,
    pub sel_bg: Color32,
    pub sel_text: Color32,
    pub sel_line: Color32,
    pub ok: Color32,
    pub ok_bg: Color32,
    /// Text on an `ok` fill.
    pub ok_ink: Color32,
    pub warn: Color32,
    pub warn_bg: Color32,
    pub bad: Color32,
    pub bad_bg: Color32,
    pub bad_line: Color32,
    pub plot_bg: Color32,
    pub plot_grid: Color32,
    pub plot_grid_center: Color32,
    pub plot_text: Color32,
    pub plot_cursor: Color32,
    /// Voltage, current and power in trend plots.
    pub series_v: Color32,
    pub series_a: Color32,
    pub series_w: Color32,
}

const fn rgb(hex: u32) -> Color32 {
    Color32::from_rgb((hex >> 16) as u8, (hex >> 8) as u8, hex as u8)
}

const GRAPHITE: Palette = Palette {
    bg0: rgb(0x0b0c0e),
    bg1: rgb(0x131517),
    bg2: rgb(0x1a1d20),
    bg3: rgb(0x23272c),
    bg4: rgb(0x30353c),
    line: rgb(0x272b31),
    line2: rgb(0x1b1e22),
    text: rgb(0xe9ebee),
    text2: rgb(0xa4abb5),
    text3: rgb(0x69717d),
    accent: rgb(0xe9ebee),
    accent_ink: rgb(0x0b0c0e),
    sel_bg: rgb(0x2c3138),
    sel_text: rgb(0xffffff),
    sel_line: rgb(0x4b525d),
    ok: rgb(0x3ddc97),
    ok_bg: rgb(0x0f3024),
    ok_ink: rgb(0x03170e),
    warn: rgb(0xf7b955),
    warn_bg: rgb(0x38290f),
    bad: rgb(0xff6b6b),
    bad_bg: rgb(0x371a1c),
    bad_line: rgb(0x6b2a2d),
    plot_bg: rgb(0x070809),
    plot_grid: rgb(0x1f2328),
    plot_grid_center: rgb(0x363c44),
    plot_text: rgb(0x69717d),
    plot_cursor: rgb(0xf2f4f7),
    series_v: rgb(0x9ec1ff),
    series_a: rgb(0xffa970),
    series_w: rgb(0xc8adff),
};

/// The skin of the new interface.
pub fn palette() -> &'static Palette {
    &GRAPHITE
}

/// Oscilloscope channel colors as on the Rigol front panel: CH1 yellow,
/// CH2 cyan, CH3 magenta, CH4 blue. Used for traces and channel controls.
pub fn channel_color(channel: u8) -> Color32 {
    match channel {
        1 => Color32::from_rgb(255, 220, 50),
        2 => Color32::from_rgb(80, 220, 255),
        3 => Color32::from_rgb(220, 100, 255),
        4 => Color32::from_rgb(80, 140, 255),
        _ => Color32::from_rgb(200, 208, 218),
    }
}

// Font families of the new interface. egui has no font weights, so each
// weight is a family of its own.
pub const UI: &str = "ui";
pub const UI_MEDIUM: &str = "ui-medium";
pub const UI_SEMIBOLD: &str = "ui-semibold";
pub const MONO: &str = "mono";
pub const MONO_SEMIBOLD: &str = "mono-semibold";
/// Material icons first, then the fallbacks of `UI`: Inter maps glyphs of
/// its own onto some icon codepoints (U+E145, U+E15B), so icons must not be
/// drawn in a family that Inter leads.
pub const ICONS: &str = "icons";

/// The bundled fonts (`assets/fonts`, SIL Open Font License): name, data
/// and the family each one leads.
const BUNDLED: [(&str, &[u8], &str); 5] = [
    (
        "Inter-Regular",
        include_bytes!("../../../assets/fonts/Inter-Regular.ttf"),
        UI,
    ),
    (
        "Inter-Medium",
        include_bytes!("../../../assets/fonts/Inter-Medium.ttf"),
        UI_MEDIUM,
    ),
    (
        "Inter-SemiBold",
        include_bytes!("../../../assets/fonts/Inter-SemiBold.ttf"),
        UI_SEMIBOLD,
    ),
    (
        "JetBrainsMono-Medium",
        include_bytes!("../../../assets/fonts/JetBrainsMono-Medium.ttf"),
        MONO,
    ),
    (
        "JetBrainsMono-SemiBold",
        include_bytes!("../../../assets/fonts/JetBrainsMono-SemiBold.ttf"),
        MONO_SEMIBOLD,
    ),
];

/// A font of one of the families above.
pub fn font(family: &str, size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(family.into()))
}

/// All fonts of the app: egui's default families with the Material icons
/// added where `egui_material_icons` adds them, plus the named families, each
/// led by its bundled font and falling back to the defaults and the icons.
pub fn font_definitions() -> FontDefinitions {
    let mut fonts = FontDefinitions::default();

    // The icon font, registered the way `egui_material_icons::initialize`
    // registers it.
    let FontInsert {
        name: icons,
        data,
        families,
    } = egui_material_icons::font_insert();
    fonts.font_data.insert(icons.clone(), Arc::new(data));
    for target in families {
        let family = fonts.families.entry(target.family).or_default();
        match target.priority {
            FontPriority::Highest => family.insert(0, icons.clone()),
            FontPriority::Lowest => family.push(icons.clone()),
        }
    }

    // Fallbacks of the named families: the default fonts and the icons.
    let proportional = fonts.families[&FontFamily::Proportional].clone();
    let mut monospace = fonts.families[&FontFamily::Monospace].clone();
    monospace.push(icons.clone());
    for name in [UI, UI_MEDIUM, UI_SEMIBOLD] {
        fonts
            .families
            .insert(FontFamily::Name(name.into()), proportional.clone());
    }
    for name in [MONO, MONO_SEMIBOLD] {
        fonts
            .families
            .insert(FontFamily::Name(name.into()), monospace.clone());
    }

    // Each bundled font leads its family; the rest stays as fallback.
    for (name, bytes, family) in BUNDLED {
        fonts
            .font_data
            .insert(name.to_owned(), Arc::new(FontData::from_static(bytes)));
        fonts
            .families
            .entry(FontFamily::Name(family.into()))
            .or_default()
            .insert(0, name.to_owned());
    }

    let mut icon_family = vec![icons.clone()];
    icon_family.extend(fonts.families[&FontFamily::Name(UI.into())].iter().cloned());
    fonts
        .families
        .insert(FontFamily::Name(ICONS.into()), icon_family);
    fonts
}

pub fn install_fonts(ctx: &Context) {
    ctx.set_fonts(font_definitions());
}

/// The egui style of the new interface, built on `base`.
pub fn console_style(base: &Style) -> Style {
    let p = palette();
    let mut style = base.clone();

    style.text_styles = [
        (TextStyle::Body, font(UI, 12.0)),
        (TextStyle::Button, font(UI_MEDIUM, 12.0)),
        (TextStyle::Small, font(UI, 10.0)),
        (TextStyle::Heading, font(UI_SEMIBOLD, 15.0)),
        (TextStyle::Monospace, font(MONO, 12.0)),
    ]
    .into();
    style.spacing.item_spacing = egui::vec2(8.0, 6.0);
    style.spacing.button_padding = egui::vec2(10.0, 5.0);

    let visuals = &mut style.visuals;
    *visuals = Visuals::dark();
    visuals.override_text_color = Some(p.text);
    visuals.panel_fill = p.bg1;
    visuals.window_fill = p.bg2;
    visuals.window_stroke = Stroke::new(1.0, p.line);
    visuals.extreme_bg_color = p.bg0;
    visuals.faint_bg_color = p.bg2;
    visuals.selection.bg_fill = p.sel_bg;
    visuals.selection.stroke = Stroke::new(1.0, p.accent);

    let widgets = &mut visuals.widgets;
    for (state, fill, stroke, text) in [
        (&mut widgets.noninteractive, p.bg1, p.line, p.text2),
        (&mut widgets.inactive, p.bg2, p.line, p.text2),
        (&mut widgets.hovered, p.bg3, p.sel_line, p.text),
        (&mut widgets.active, p.sel_bg, p.sel_line, p.text),
        (&mut widgets.open, p.sel_bg, p.line, p.text),
    ] {
        state.bg_fill = fill;
        state.weak_bg_fill = fill;
        state.bg_stroke = Stroke::new(1.0, stroke);
        state.fg_stroke = Stroke::new(1.0, text);
        state.corner_radius = CornerRadius::same(6);
    }
    style
}

#[cfg(test)]
mod tests {
    use eframe::egui::{Color32, FontDefinitions, FontFamily, FontId, Style, TextStyle};

    use super::*;

    #[test]
    fn graphite_tokens_match_the_spec() {
        let p = palette();
        assert_eq!(p.bg0, Color32::from_rgb(0x0b, 0x0c, 0x0e));
        assert_eq!(p.bg1, Color32::from_rgb(0x13, 0x15, 0x17));
        assert_eq!(p.line, Color32::from_rgb(0x27, 0x2b, 0x31));
        assert_eq!(p.text, Color32::from_rgb(0xe9, 0xeb, 0xee));
        assert_eq!(p.text3, Color32::from_rgb(0x69, 0x71, 0x7d));
        assert_eq!(p.ok, Color32::from_rgb(0x3d, 0xdc, 0x97));
        assert_eq!(p.warn, Color32::from_rgb(0xf7, 0xb9, 0x55));
        assert_eq!(p.bad, Color32::from_rgb(0xff, 0x6b, 0x6b));
        assert_eq!(p.plot_bg, Color32::from_rgb(0x07, 0x08, 0x09));
        assert_eq!(p.series_a, Color32::from_rgb(0xff, 0xa9, 0x70));
    }

    #[test]
    fn fonts_keep_the_default_families_and_add_named_ones() {
        let defaults = FontDefinitions::default();
        let defs = font_definitions();

        let mut proportional = defaults.families[&FontFamily::Proportional].clone();
        proportional.push("material-icons".to_owned());
        assert_eq!(defs.families[&FontFamily::Proportional], proportional);
        assert_eq!(
            defs.families[&FontFamily::Monospace],
            defaults.families[&FontFamily::Monospace]
        );

        for name in [UI, UI_MEDIUM, UI_SEMIBOLD, MONO, MONO_SEMIBOLD] {
            let family = &defs.families[&FontFamily::Name(name.into())];
            assert_eq!(
                family.last().map(String::as_str),
                Some("material-icons"),
                "{name}"
            );
        }
        for (family, names) in &defs.families {
            for name in names {
                assert!(defs.font_data.contains_key(name), "{family:?} names {name}");
            }
        }
    }

    #[test]
    fn named_families_start_with_the_bundled_fonts() {
        let defs = font_definitions();
        let first = |name: &str| defs.families[&FontFamily::Name(name.into())][0].clone();
        assert_eq!(first(UI), "Inter-Regular");
        assert_eq!(first(UI_MEDIUM), "Inter-Medium");
        assert_eq!(first(UI_SEMIBOLD), "Inter-SemiBold");
        assert_eq!(first(MONO), "JetBrainsMono-Medium");
        assert_eq!(first(MONO_SEMIBOLD), "JetBrainsMono-SemiBold");
    }

    #[test]
    fn the_icon_family_starts_with_the_icon_font_and_falls_back_like_ui() {
        let defs = font_definitions();
        let family = |name: &str| defs.families[&FontFamily::Name(name.into())].clone();
        let icons = family(ICONS);
        // Inter maps private-use glyphs onto icon codepoints (ICON_ADD, ICON_REMOVE).
        assert_eq!(icons[0], egui_material_icons::font_insert().name);
        let ui = family(UI);
        assert_eq!(icons[1..], ui[..]);
    }

    #[test]
    fn console_style_uses_the_tokens_and_named_fonts() {
        let style = console_style(&Style::default());
        let p = palette();
        assert_eq!(style.visuals.panel_fill, p.bg1);
        assert_eq!(style.visuals.override_text_color, Some(p.text));
        let id = |size: f32, family: &str| FontId::new(size, FontFamily::Name(family.into()));
        assert_eq!(style.text_styles[&TextStyle::Body], id(12.0, UI));
        assert_eq!(style.text_styles[&TextStyle::Button], id(12.0, UI_MEDIUM));
        assert_eq!(style.text_styles[&TextStyle::Small], id(10.0, UI));
        assert_eq!(style.text_styles[&TextStyle::Monospace], id(12.0, MONO));
        assert_eq!(font(MONO_SEMIBOLD, 14.0), id(14.0, MONO_SEMIBOLD));
    }
}
