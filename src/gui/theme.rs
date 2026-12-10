use gpui::{rgb, Hsla, Rgba};

// "Linen Paper": a light theme from the olive palette family. Linen and paper
// surfaces, dark olive ink, olive for actions, sage for selection.
pub const PAPER: u32 = 0xF7F6F0;
pub const LINEN: u32 = 0xF2EDE3;
pub const SAND: u32 = 0xE4DDC7;
pub const STONE: u32 = 0xD9D2C4;
pub const SAGE_LINE: u32 = 0xA8B18A;
pub const EDGE: u32 = 0x8FA36A;
pub const CONTROL: u32 = 0x748A3B;
pub const OLIVE: u32 = 0x4E6124;
pub const INK_SOFT: u32 = 0x3B3F2A;
pub const INK: u32 = 0x23261B;
pub const SAGE: u32 = 0xAFC18B;
pub const GOLD: u32 = 0xE2C07A;
pub const WARN_BG: u32 = 0xF6E6A8;
pub const ERR: u32 = 0xE58A62;
pub const HEALTHY: u32 = 0x5E6F2D;

pub fn c(hex: u32) -> Rgba {
    rgb(hex)
}

pub fn alpha(hex: u32, a: f32) -> Hsla {
    let mut color: Hsla = rgb(hex).into();
    color.a = a;
    color
}

/// GPUI cannot always resolve its default system font on Linux, so the first
/// installed family from each list is set explicitly.
pub const FONT_PREFERENCE: &[&str] = &[
    "Inter",
    "Helvetica Neue",
    "Segoe UI",
    "Ubuntu",
    "Noto Sans",
    "Cantarell",
    "DejaVu Sans",
    "Arial",
];

pub const MONO_PREFERENCE: &[&str] = &[
    "JetBrains Mono",
    "SF Mono",
    "Menlo",
    "Cascadia Mono",
    "Consolas",
    "Ubuntu Mono",
    "DejaVu Sans Mono",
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

    fn assert_aa(fg: u32, bg: u32, min: f64) {
        let ratio = contrast(fg, bg);
        assert!(ratio >= min, "{fg:06x} on {bg:06x} is {ratio:.2}");
    }

    #[test]
    fn ink_is_readable_on_every_surface() {
        for surface in [PAPER, LINEN, SAND, STONE, SAGE, GOLD, WARN_BG, ERR] {
            assert_aa(INK, surface, 4.5);
        }
        for surface in [PAPER, LINEN, SAND, SAGE] {
            assert_aa(INK_SOFT, surface, 4.5);
        }
    }

    #[test]
    fn primary_actions_and_controls_are_legible() {
        assert_aa(PAPER, OLIVE, 4.5);
        assert_aa(PAPER, INK_SOFT, 4.5);
        assert_aa(PAPER, INK, 4.5);
        assert_aa(OLIVE, PAPER, 4.5);
        assert_aa(CONTROL, PAPER, 3.0);
        assert_aa(OLIVE, SAGE, 3.0);
    }
}
