use std::collections::HashMap;
use std::sync::{LazyLock, RwLock};

use gpui::{FontWeight, Pixels, Rgba, px};

static COLOR_OVERRIDES: LazyLock<RwLock<HashMap<String, Rgba>>> =
    LazyLock::new(|| RwLock::new(HashMap::new()));
static FONT_OVERRIDES: LazyLock<RwLock<HashMap<String, String>>> =
    LazyLock::new(|| RwLock::new(HashMap::new()));
static SIZE_OVERRIDES: LazyLock<RwLock<HashMap<String, f32>>> =
    LazyLock::new(|| RwLock::new(HashMap::new()));

pub fn set_config_overrides(
    colors: HashMap<String, Rgba>,
    fonts: HashMap<String, String>,
    sizes: HashMap<String, f32>,
) {
    if let Ok(mut m) = COLOR_OVERRIDES.write() {
        m.clear();
        m.extend(colors);
    }
    if let Ok(mut m) = FONT_OVERRIDES.write() {
        m.clear();
        m.extend(fonts);
    }
    if let Ok(mut m) = SIZE_OVERRIDES.write() {
        m.clear();
        m.extend(sizes);
    }
}

/// Update only the root_bg alpha in the override map so `color::ROOT_BG()`
/// returns the correct value even before `apply_theme` has been called
/// (e.g. first launch / restart before any appearance change).
pub fn override_root_bg_alpha(alpha: f32) {
    if let Ok(mut m) = COLOR_OVERRIDES.write() {
        let bg = m
            .entry("root_bg".to_string())
            .or_insert(rgb_const(0x0e, 0x10, 0x15));
        bg.a = alpha;
    }
}

fn color_override(key: &str, default: Rgba) -> Rgba {
    if let Ok(m) = COLOR_OVERRIDES.read() {
        if let Some(v) = m.get(key) {
            return *v;
        }
    }
    default
}

fn font_override(key: &str, default: &str) -> String {
    if let Ok(m) = FONT_OVERRIDES.read() {
        if let Some(s) = m.get(key) {
            return s.clone();
        }
    }
    default.to_string()
}

fn size_override(key: &str, default: f32) -> f32 {
    if let Ok(m) = SIZE_OVERRIDES.read() {
        if let Some(v) = m.get(key) {
            return *v;
        }
    }
    default
}

const fn rgb_const(r: u8, g: u8, b: u8) -> Rgba {
    Rgba {
        r: r as f32 / 255.0,
        g: g as f32 / 255.0,
        b: b as f32 / 255.0,
        a: 1.0,
    }
}

const fn rgba_const(r: u8, g: u8, b: u8, a: u8) -> Rgba {
    Rgba {
        r: r as f32 / 255.0,
        g: g as f32 / 255.0,
        b: b as f32 / 255.0,
        a: a as f32 / 255.0,
    }
}

pub mod color {
    #![allow(non_snake_case)]
    use super::*;

    pub fn TEXT_PRIMARY() -> Rgba {
        color_override("text_primary", rgb_const(0xf1, 0xf3, 0xf7))
    }
    pub fn TEXT_SECONDARY() -> Rgba {
        color_override("text_secondary", rgb_const(0x9a, 0xa3, 0xb2))
    }
    pub fn TEXT_MUTED() -> Rgba {
        color_override("text_muted", rgb_const(0x5e, 0x67, 0x78))
    }

    pub fn SUCCESS() -> Rgba {
        color_override("success", rgb_const(0x34, 0xd3, 0x99))
    }
    pub fn WARNING() -> Rgba {
        color_override("warning", rgb_const(0xfb, 0xbf, 0x24))
    }
    pub fn DANGER() -> Rgba {
        color_override("danger", rgb_const(0xf8, 0x71, 0x71))
    }
    pub fn ACCENT() -> Rgba {
        color_override("accent", rgb_const(0x60, 0xa5, 0xfa))
    }

    pub fn ROOT_BG() -> Rgba {
        color_override("root_bg", rgb_const(0x0e, 0x10, 0x15))
    }
    pub fn ROOT_SURFACE() -> Rgba {
        color_override("root_surface", rgb_const(0x14, 0x17, 0x1e))
    }
    pub fn TILE_BG() -> Rgba {
        color_override("tile_bg", rgba_const(0xff, 0xff, 0xff, 0x09))
    }
    pub fn TILE_BORDER() -> Rgba {
        color_override("tile_border", rgba_const(0xff, 0xff, 0xff, 0x0f))
    }
    pub fn TILE_BG_HOVER() -> Rgba {
        color_override("tile_bg_hover", rgba_const(0xff, 0xff, 0xff, 0x16))
    }
    pub fn BTN_BG() -> Rgba {
        color_override("btn_bg", rgba_const(0xff, 0xff, 0xff, 0x0d))
    }
    pub fn BTN_BG_HOVER() -> Rgba {
        color_override("btn_bg_hover", rgba_const(0xff, 0xff, 0xff, 0x1f))
    }
    pub fn BTN_BORDER_HOVER() -> Rgba {
        color_override("btn_border_hover", rgba_const(0xff, 0xff, 0xff, 0x29))
    }
    pub fn BTN_BG_PRESS() -> Rgba {
        color_override("btn_bg_press", rgba_const(0xff, 0xff, 0xff, 0x2e))
    }
    pub fn ACTION_BORDER() -> Rgba {
        color_override("action_border", rgba_const(0xff, 0xff, 0xff, 0x12))
    }

    pub fn PILL_BG() -> Rgba {
        color_override("pill_bg", rgba_const(0xff, 0xff, 0xff, 0x0d))
    }
    pub fn PILL_BORDER() -> Rgba {
        color_override("pill_border", rgba_const(0xff, 0xff, 0xff, 0x12))
    }
    pub fn PILL_BG_HOVER() -> Rgba {
        color_override("pill_bg_hover", rgba_const(0xff, 0xff, 0xff, 0x1a))
    }
    pub fn PILL_BORDER_HOVER() -> Rgba {
        color_override("pill_border_hover", rgba_const(0xff, 0xff, 0xff, 0x24))
    }

    pub fn MENU_BG() -> Rgba {
        color_override("menu_bg", rgba_const(0x12, 0x15, 0x1c, 0xf5))
    }
    pub fn MENU_BORDER() -> Rgba {
        color_override("menu_border", rgba_const(0xff, 0xff, 0xff, 0x1f))
    }
    pub fn MENU_ITEM_SELECTED() -> Rgba {
        color_override("menu_item_selected", rgba_const(0xff, 0xff, 0xff, 0x1a))
    }
    pub fn MENU_SEPARATOR() -> Rgba {
        color_override("menu_separator", rgba_const(0xff, 0xff, 0xff, 0x14))
    }

    pub fn ICON_BOX_BG() -> Rgba {
        color_override("icon_box_bg", rgba_const(0xff, 0xff, 0xff, 0x0d))
    }
    pub fn ICON_BOX_BORDER() -> Rgba {
        color_override("icon_box_border", rgba_const(0xff, 0xff, 0xff, 0x12))
    }
    pub fn GRID_LINE() -> Rgba {
        color_override("grid_line", rgba_const(0xff, 0xff, 0xff, 0x1c))
    }
    pub fn DOT() -> Rgba {
        color_override("dot", rgba_const(0xff, 0xff, 0xff, 0x4b))
    }
}

pub mod radius {
    use super::*;
    pub const ROOT: Pixels = px(14.);
    pub const TILE: Pixels = px(10.);
    pub const BTN: Pixels = px(7.);
    pub const PILL: Pixels = px(12.);
    pub const MENU: Pixels = px(10.);
    pub const MENUITEM: Pixels = px(6.);
    pub const ICONBOX: Pixels = px(8.);
}

pub mod font {
    #![allow(non_snake_case)]
    use super::*;

    pub fn FAMILY() -> String {
        font_override("font_family", "Segoe UI")
    }
    pub fn PILL_FAMILY() -> String {
        font_override("font_pill_family", "IBM Plex Sans")
    }
    pub fn TITLE_SIZE() -> Pixels {
        px(size_override("font_title_size", 12.0))
    }
    pub fn SUBTITLE_SIZE() -> Pixels {
        px(size_override("font_subtitle_size", 10.5))
    }
    pub fn PILL_SIZE() -> Pixels {
        px(size_override("font_pill_size", 10.0))
    }
    pub fn MENU_SIZE() -> Pixels {
        px(size_override("font_menu_size", 11.0))
    }
    pub fn TITLE_WEIGHT() -> FontWeight {
        FontWeight::SEMIBOLD
    }
    pub fn PILL_WEIGHT() -> FontWeight {
        FontWeight::NORMAL
    }
    /// Second-line stats. Medium is a real face, not a synthesized bold.
    pub fn DETAIL_WEIGHT() -> FontWeight {
        FontWeight::MEDIUM
    }
}

/// Accent color choices mirrored by the settings UI.
pub const ACCENT_CHOICES: [(&str, &str, Rgba); 5] = [
    ("blue", "Blue", rgb_const(0x60, 0xa5, 0xfa)),
    ("violet", "Violet", rgb_const(0xa7, 0x8b, 0xfa)),
    ("emerald", "Emerald", rgb_const(0x34, 0xd3, 0x99)),
    ("amber", "Amber", rgb_const(0xfb, 0xbf, 0x24)),
    ("rose", "Rose", rgb_const(0xfb, 0x71, 0x85)),
];

/// Theme preference choices.
pub const THEME_CHOICES: [(&str, &str); 3] = [
    ("dark", "Dark"),
    ("light", "Light"),
    ("system", "System"),
];

/// Backdrop choices.
pub const BACKDROP_CHOICES: [(&str, &str); 5] = [
    ("mica", "Mica"),
    ("acrylic", "Acrylic"),
    ("solid", "Solid"),
    ("hyperglass", "HyperGlass"),
    ("none", "None"),
];

/// Returns the base color overrides for a given theme name.
pub fn theme_colors(theme: &str) -> HashMap<String, Rgba> {
    let mut m = HashMap::new();
    let is_dark = theme != "light";
    if is_dark {
        m.insert("root_bg".to_string(), rgb_const(0x0e, 0x10, 0x15));
        m.insert("text_primary".to_string(), rgb_const(0xf1, 0xf3, 0xf7));
        m.insert("text_secondary".to_string(), rgb_const(0x9a, 0xa3, 0xb2));
        m.insert("text_muted".to_string(), rgb_const(0x5e, 0x67, 0x78));
        m.insert("menu_bg".to_string(), rgba_const(0x16, 0x18, 0x1d, 0xf5));
        m.insert("menu_border".to_string(), rgba_const(0xff, 0xff, 0xff, 0x1f));
        m.insert("menu_item_selected".to_string(), rgba_const(0xff, 0xff, 0xff, 0x1a));
        m.insert("menu_separator".to_string(), rgba_const(0xff, 0xff, 0xff, 0x14));
    } else {
        m.insert("root_bg".to_string(), rgb_const(0xee, 0xf1, 0xf6));
        m.insert("text_primary".to_string(), rgb_const(0x14, 0x18, 0x21));
        m.insert("text_secondary".to_string(), rgb_const(0x37, 0x41, 0x51));
        m.insert("text_muted".to_string(), rgb_const(0x5b, 0x64, 0x72));
        m.insert("menu_bg".to_string(), rgba_const(0xf8, 0xf9, 0xfb, 0xf8));
        m.insert("menu_border".to_string(), rgba_const(0x00, 0x00, 0x00, 0x18));
        m.insert("menu_item_selected".to_string(), rgba_const(0x00, 0x00, 0x00, 0x10));
        m.insert("menu_separator".to_string(), rgba_const(0x00, 0x00, 0x00, 0x10));
    }
    m
}
