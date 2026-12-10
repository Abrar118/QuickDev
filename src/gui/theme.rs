use gpui::{rgb, Rgba};

// Olive "Midnight Garden" palette: #0F1A12 #4E6124 #748A3B #AFC18B #E4DDC7.
// Surfaces are tints of the canvas toward the olive hue; ERR and WARN are the
// terracotta and gold from the same olive palette family, since status needs hues
// the five base colours do not provide.
pub const BG: u32 = 0x0F1A12;
pub const PANEL: u32 = 0x162314;
pub const RAISED: u32 = 0x1E2D1A;
pub const SELECT: u32 = 0x2A3D1E;
pub const BORDER: u32 = 0x34472A;
pub const EDGE: u32 = 0x4E6124;
pub const CONTROL: u32 = 0x748A3B;
pub const TEXT: u32 = 0xE4DDC7;
pub const DIM: u32 = 0xA2AC88;
pub const ACCENT: u32 = 0xAFC18B;
pub const ACCENT_HOVER: u32 = 0xC3D2A4;
pub const ON_ACCENT: u32 = BG;
pub const OK: u32 = 0x9DB35B;
pub const WARN: u32 = 0xE2C07A;
pub const ERR: u32 = 0xE58A62;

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

#[cfg(test)]
mod tests {
    use super::*;

    fn luminance(hex: u32) -> f64 {
        let channel = |shift: u32| {
            let v = ((hex >> shift) & 0xFF) as f64 / 255.0;
            if v <= 0.03928 {
                v / 12.92
            } else {
                ((v + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * channel(16) + 0.7152 * channel(8) + 0.0722 * channel(0)
    }

    fn contrast(a: u32, b: u32) -> f64 {
        let (hi, lo) = (
            luminance(a).max(luminance(b)),
            luminance(a).min(luminance(b)),
        );
        (hi + 0.05) / (lo + 0.05)
    }

    #[test]
    fn text_roles_meet_aa_on_every_surface() {
        for surface in [BG, PANEL, RAISED, SELECT] {
            for fg in [TEXT, DIM, ACCENT, OK, WARN, ERR] {
                assert!(
                    contrast(fg, surface) >= 4.5,
                    "{fg:06x} on {surface:06x} is {:.2}",
                    contrast(fg, surface)
                );
            }
        }
    }

    #[test]
    fn primary_button_and_form_borders_are_legible() {
        assert!(contrast(ON_ACCENT, ACCENT) >= 4.5);
        assert!(contrast(ON_ACCENT, ACCENT_HOVER) >= 4.5);
        assert!(contrast(CONTROL, PANEL) >= 3.0);
        assert!(contrast(CONTROL, BG) >= 3.0);
    }
}
