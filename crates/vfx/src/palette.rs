//! Two-tone anime VFX palette matching `finktheartist/sakuga-vfx/skills/sakuga-vfx/core.js`.

use tiny_skia::Color;

/// Pure white cel highlight fill (`#ffffff`).
pub const FILL: (u8, u8, u8) = (0xff, 0xff, 0xff);
/// Soft lavender cel shadow (`#b8b3ff`).
pub const SHADE: (u8, u8, u8) = (0xb8, 0xb3, 0xff);
/// Deep lavender shadow (`#8f8df7`).
pub const SHADE_DEEP: (u8, u8, u8) = (0x8f, 0x8d, 0xf7);
/// Violet ink outline (`#5a4fd8`).
pub const LINE: (u8, u8, u8) = (0x5a, 0x4f, 0xd8);
/// Hot-pink sakuga accent (`#ff5fa8`).
pub const ACCENT: (u8, u8, u8) = (0xff, 0x5f, 0xa8);
/// Deep navy manga ink (`#1d1a4a`).
pub const INK: (u8, u8, u8) = (0x1d, 0x1a, 0x4a);

#[inline]
pub fn with_alpha(rgb: (u8, u8, u8), alpha: f32) -> Color {
    let a = (alpha.clamp(0.0, 1.0) * 255.0).round() as u8;
    Color::from_rgba8(rgb.0, rgb.1, rgb.2, a)
}
