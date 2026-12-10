use gpui::{rgb, Rgba};

pub const BG: u32 = 0x0e1116;
pub const PANEL: u32 = 0x151922;
pub const RAISED: u32 = 0x1c222d;
pub const BORDER: u32 = 0x2a313d;
pub const TEXT: u32 = 0xe7eaf0;
pub const DIM: u32 = 0x8a93a3;
pub const ACCENT: u32 = 0x6ea8fe;
pub const OK: u32 = 0x4ade80;
pub const WARN: u32 = 0xfbbf24;
pub const ERR: u32 = 0xf87171;

pub fn c(hex: u32) -> Rgba {
    rgb(hex)
}

/// GPUI cannot always resolve its default system font on Linux, so the first
/// installed family from this list is set explicitly.
pub const FONT_PREFERENCE: &[&str] = &[
    "Inter",
    "Ubuntu",
    "Noto Sans",
    "Cantarell",
    "Segoe UI",
    "Helvetica Neue",
    "DejaVu Sans",
    "Liberation Sans",
    "Arial",
];
