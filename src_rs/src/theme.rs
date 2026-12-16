use gpui::{FontWeight, Pixels, Rgba, px, rgb, rgba};

pub mod color {
    use super::*;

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

    pub const TEXT_PRIMARY: Rgba = rgb_const(0xf1, 0xf3, 0xf7);
    pub const TEXT_SECONDARY: Rgba = rgb_const(0x9a, 0xa3, 0xb2);
    pub const TEXT_MUTED: Rgba = rgb_const(0x5e, 0x67, 0x78);

    pub const SUCCESS: Rgba = rgb_const(0x34, 0xd3, 0x99);
    pub const WARNING: Rgba = rgb_const(0xfb, 0xbf, 0x24);
    pub const DANGER: Rgba = rgb_const(0xf8, 0x71, 0x71);
    pub const ACCENT: Rgba = rgb_const(0x60, 0xa5, 0xfa);

    pub const ROOT_BG: Rgba = rgba_const(0x0e, 0x10, 0x12, 0xc2);
    pub const ROOT_BORDER: Rgba = rgba_const(0xff, 0xff, 0xff, 0x17);

    pub const TILE_BG: Rgba = rgba_const(0xff, 0xff, 0xff, 0x09);
    pub const TILE_BORDER: Rgba = rgba_const(0xff, 0xff, 0xff, 0x0f);
    pub const TILE_BG_HOVER: Rgba = rgba_const(0xff, 0xff, 0xff, 0x0e);
    pub const TILE_BORDER_HOVER: Rgba = rgba_const(0xff, 0xff, 0xff, 0x1a);

    pub const BTN_BG: Rgba = rgba_const(0xff, 0xff, 0xff, 0x0d);
    pub const BTN_BORDER: Rgba = rgba_const(0xff, 0xff, 0xff, 0x14);
    pub const BTN_BG_HOVER: Rgba = rgba_const(0xff, 0xff, 0xff, 0x1f);
    pub const BTN_BORDER_HOVER: Rgba = rgba_const(0xff, 0xff, 0xff, 0x29);
    pub const BTN_BG_PRESS: Rgba = rgba_const(0xff, 0xff, 0xff, 0x2e);
    pub const ACTION_BORDER: Rgba = rgba_const(0xff, 0xff, 0xff, 0x12);

    pub const PILL_BG: Rgba = rgba_const(0xff, 0xff, 0xff, 0x0d);
    pub const PILL_BORDER: Rgba = rgba_const(0xff, 0xff, 0xff, 0x12);
    pub const PILL_BG_HOVER: Rgba = rgba_const(0xff, 0xff, 0xff, 0x1a);
    pub const PILL_BORDER_HOVER: Rgba = rgba_const(0xff, 0xff, 0xff, 0x24);

    pub const MENU_BG: Rgba = rgba_const(0x12, 0x15, 0x1c, 0xf5);
    pub const MENU_BORDER: Rgba = rgba_const(0xff, 0xff, 0xff, 0x1f);
    pub const MENU_ITEM_SELECTED: Rgba = rgba_const(0xff, 0xff, 0xff, 0x1a);
    pub const MENU_SEPARATOR: Rgba = rgba_const(0xff, 0xff, 0xff, 0x14);

    pub const ICON_BOX_BG: Rgba = rgba_const(0xff, 0xff, 0xff, 0x0d);
    pub const ICON_BOX_BORDER: Rgba = rgba_const(0xff, 0xff, 0xff, 0x12);
    pub const GRID_LINE: Rgba = rgba_const(0xff, 0xff, 0xff, 0x1c);
    pub const DOT: Rgba = rgba_const(0xff, 0xff, 0xff, 0x4b);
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
    use super::*;
    pub const FAMILY: &str = "Segoe UI";
    /// IBM Plex Sans has tabular digits (and figure space) in every weight, so
    /// right-aligned dynamic numbers do not change the width of their container.
    pub const PILL_FAMILY: &str = "IBM Plex Sans Medium";
    pub const TITLE_SIZE: Pixels = px(12.);
    pub const SUBTITLE_SIZE: Pixels = px(10.5);
    pub const PILL_SIZE: Pixels = px(10.);
    pub const MENU_SIZE: Pixels = px(11.);
    pub const TITLE_WEIGHT: FontWeight = FontWeight::SEMIBOLD;
    pub const PILL_WEIGHT: FontWeight = FontWeight::MEDIUM;
}
