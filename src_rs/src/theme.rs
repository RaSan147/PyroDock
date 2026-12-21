use std::collections::HashMap;
use std::sync::OnceLock;

use gpui::{FontWeight, Pixels, Rgba, px};

static COLOR_OVERRIDES: OnceLock<HashMap<String, Rgba>> = OnceLock::new();
static FONT_OVERRIDES: OnceLock<HashMap<String, String>> = OnceLock::new();
static SIZE_OVERRIDES: OnceLock<HashMap<String, f32>> = OnceLock::new();

pub fn set_config_overrides(colors: HashMap<String, Rgba>, fonts: HashMap<String, String>, sizes: HashMap<String, f32>) {
    let _ = COLOR_OVERRIDES.set(colors);
    let _ = FONT_OVERRIDES.set(fonts);
    let _ = SIZE_OVERRIDES.set(sizes);
}

fn color_override(key: &str, default: Rgba) -> Rgba {
    COLOR_OVERRIDES.get().and_then(|m| m.get(key)).copied().unwrap_or(default)
}

fn font_override<'a>(key: &'a str, default: &'a str) -> &'a str {
    FONT_OVERRIDES.get().and_then(|m| m.get(key)).map(|s| s.as_str()).unwrap_or(default)
}

fn size_override(key: &str, default: f32) -> f32 {
    SIZE_OVERRIDES.get().and_then(|m| m.get(key)).copied().unwrap_or(default)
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
        color_override("root_bg", rgb_const(0x12, 0x14, 0x17))
    }
    pub fn TILE_BG() -> Rgba {
        color_override("tile_bg", rgba_const(0xff, 0xff, 0xff, 0x09))
    }
    pub fn TILE_BORDER() -> Rgba {
        color_override("tile_border", rgba_const(0xff, 0xff, 0xff, 0x0f))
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

    pub fn FAMILY() -> &'static str {
        font_override("font_family", "IBM Plex Sans")
    }
    /// IBM Plex Sans has tabular digits (and figure space) in every weight, so
    /// right-aligned dynamic numbers do not change the width of their container.
    pub fn PILL_FAMILY() -> &'static str {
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
        FontWeight::MEDIUM
    }
}
