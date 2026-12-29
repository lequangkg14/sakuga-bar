//! Live anime VFX primitives: punchy impact bursts, cel-shaded smoke puffs,
//! Yutapon rotating debris cubes, Shunpo afterimages, and vector katakana SFX lettering.

use std::collections::HashMap;
use std::f32::consts::TAU;

use motion::{clamp, ease_back, ease_in, ease_out, lerp};
use tiny_skia::{FillRule, Paint, Path, PathBuilder, Pixmap, Stroke, Transform};

use crate::palette;
use crate::svg_path::parse_svg_path;
use crate::words;

struct Rng(u32);

impl Rng {
    fn next_f32(&mut self) -> f32 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        self.0 = x;
        (x as f32) / (u32::MAX as f32)
    }

    fn range(&mut self, a: f32, b: f32) -> f32 {
        a + (b - a) * self.next_f32()
    }
}

struct Burst {
    t: f32,
    life: f32,
    x: f32,
    y: f32,
    radius: f32,
    rot: f32,
    spikes: Vec<f32>,
    rays: Vec<(f32, f32, f32)>,
}

struct PuffLobe {
    angle: f32,
    dist: f32,
    radius: f32,
}

struct Puff {
    t: f32,
    life: f32,
    x: f32,
    y: f32,
    vx: f32,
    vy: f32,
    lobes: Vec<PuffLobe>,
}

struct DebrisCube {
    t: f32,
    life: f32,
    x: f32,
    y: f32,
    vx: f32,
    vy: f32,
    size: f32,
    rot: f32,
    vrot: f32,
    accent: bool,
}

struct Shunpo {
    t: f32,
    life: f32,
    x0: f32,
    y0: f32,
    x1: f32,
    y1: f32,
    w: f32,
    h: f32,
}

struct WordFx {
    t: f32,
    life: f32,
    key: &'static str,
    x: f32,
    y: f32,
    scale: f32,
    angle: f32,
}

/// Manages active Sakuga VFX instances and caches parsed vector SFX paths.
pub struct FxEngine {
    rng: Rng,
    bursts: Vec<Burst>,
    puffs: Vec<Puff>,
    debris: Vec<DebrisCube>,
    shunpos: Vec<Shunpo>,
    word_fx: Vec<WordFx>,
    word_cache: HashMap<&'static str, Path>,
}

impl Default for FxEngine {
    fn default() -> Self {
        Self::new()
    }
}

impl FxEngine {
    pub fn new() -> Self {
        Self {
            rng: Rng(0x5A4B_9A1F),
            bursts: Vec::new(),
            puffs: Vec::new(),
            debris: Vec::new(),
            shunpos: Vec::new(),
            word_fx: Vec::new(),
            word_cache: HashMap::new(),
        }
    }

    pub fn is_active(&self) -> bool {
        !self.bursts.is_empty()
            || !self.puffs.is_empty()
            || !self.debris.is_empty()
            || !self.shunpos.is_empty()
            || !self.word_fx.is_empty()
    }

    pub fn clear(&mut self) {
        self.bursts.clear();
        self.puffs.clear();
        self.debris.clear();
        self.shunpos.clear();
        self.word_fx.clear();
    }

    /// Punchy composite click impact: big spiked burst, twin smoke puffs,
    /// Yutapon rotating debris cubes, and bold katakana SFX word.
    pub fn spawn_click_impact(&mut self, x: f32, y: f32, scale: f32, word: &'static str) {
        self.spawn_burst(x, y, 62.0 * scale);
        self.spawn_puff(x - 24.0 * scale, y - 10.0 * scale, -44.0 * scale, -38.0 * scale, 16.0 * scale);
        self.spawn_puff(x + 24.0 * scale, y - 10.0 * scale, 44.0 * scale, -38.0 * scale, 16.0 * scale);
        self.spawn_debris(x, y, 7, scale);
        let angle = self.rng.range(-10.0, 6.0);
        self.spawn_word(word, x + 6.0 * scale, y - 64.0 * scale, 0.175 * scale, angle);
    }

    /// Spiked impact burst + 2-frame flash + bold hot-pink accent rays.
    pub fn spawn_burst(&mut self, x: f32, y: f32, radius: f32) {
        let spike_count = 16usize;
        let mut spikes = Vec::with_capacity(spike_count * 2);
        for i in 0..(spike_count * 2) {
            if i % 2 == 1 {
                spikes.push(self.rng.range(0.32, 0.48));
            } else {
                spikes.push(self.rng.range(0.80, 1.24));
            }
        }
        let mut rays = Vec::with_capacity(10);
        for i in 0..10 {
            let a = (i as f32 / 10.0) * TAU + self.rng.range(-0.18, 0.22);
            let l = self.rng.range(1.26, 1.78);
            let w = self.rng.range(0.042, 0.072);
            rays.push((a, l, w));
        }
        let rot = self.rng.range(0.0, TAU);
        self.bursts.push(Burst {
            t: 0.0,
            life: 0.40,
            x,
            y,
            radius,
            rot,
            spikes,
            rays,
        });
    }

    /// Multi-lobe cel-shaded smoke puff (Yoshinari style).
    pub fn spawn_puff(&mut self, x: f32, y: f32, vx: f32, vy: f32, size: f32) {
        let n = 5usize;
        let mut lobes = Vec::with_capacity(n);
        for i in 0..n {
            lobes.push(PuffLobe {
                angle: (i as f32 / n as f32) * TAU + self.rng.range(0.0, 0.55),
                dist: self.rng.range(0.28, 0.85) * size,
                radius: self.rng.range(0.55, 1.0) * size,
            });
        }
        self.puffs.push(Puff {
            t: 0.0,
            life: 0.72,
            x,
            y,
            vx,
            vy,
            lobes,
        });
    }

    /// Rotating 2-tone cel-shaded debris cubes flying outward with gravity (Yutapon style).
    pub fn spawn_debris(&mut self, x: f32, y: f32, count: usize, scale: f32) {
        for i in 0..count {
            let a = self.rng.range(-std::f32::consts::PI * 0.95, -std::f32::consts::PI * 0.05);
            let spd = self.rng.range(110.0, 260.0) * scale;
            self.debris.push(DebrisCube {
                t: 0.0,
                life: self.rng.range(0.45, 0.68),
                x,
                y,
                vx: a.cos() * spd,
                vy: a.sin() * spd,
                size: self.rng.range(8.0, 15.0) * scale,
                rot: self.rng.range(0.0, TAU),
                vrot: self.rng.range(-9.0, 9.0),
                accent: i % 3 == 0,
            });
        }
    }

    /// Three flat-lavender afterimage ghosts dashing from `(x0, y0)` to `(x1, y1)`.
    pub fn spawn_shunpo(&mut self, x0: f32, y0: f32, x1: f32, y1: f32, w: f32, h: f32) {
        if (x1 - x0).abs() < 4.0 && (y1 - y0).abs() < 4.0 {
            return;
        }
        self.shunpos.push(Shunpo {
            t: 0.0,
            life: 0.30,
            x0,
            y0,
            x1,
            y1,
            w,
            h,
        });
    }

    /// Spawn a brushed manga katakana SFX word.
    pub fn spawn_word(&mut self, key: &'static str, x: f32, y: f32, scale: f32, angle_deg: f32) {
        if words::get(key).is_none() {
            return;
        }
        self.word_cache.entry(key).or_insert_with(|| {
            words::get(key)
                .and_then(|w| parse_svg_path(w.path))
                .expect("embedded word path must parse")
        });
        self.word_fx.push(WordFx {
            t: 0.0,
            life: 0.64,
            key,
            x,
            y,
            scale,
            angle: angle_deg.to_radians(),
        });
    }

    pub fn tick(&mut self, dt: f32) {
        let dt = clamp(dt, 0.0, 0.05);
        for b in &mut self.bursts {
            b.t += dt;
        }
        self.bursts.retain(|b| b.t < b.life);

        for p in &mut self.puffs {
            p.t += dt;
        }
        self.puffs.retain(|p| p.t < p.life);

        for d in &mut self.debris {
            d.t += dt;
            d.x += d.vx * dt;
            d.y += d.vy * dt;
            d.vy += 420.0 * dt; // anime gravity drop
            d.rot += d.vrot * dt;
        }
        self.debris.retain(|d| d.t < d.life);

        for s in &mut self.shunpos {
            s.t += dt;
        }
        self.shunpos.retain(|s| s.t < s.life);

        for w in &mut self.word_fx {
            w.t += dt;
        }
        self.word_fx.retain(|w| w.t < w.life);
    }

    pub fn draw(&self, pixmap: &mut Pixmap) {
        for s in &self.shunpos {
            draw_shunpo(pixmap, s);
        }
        for p in &self.puffs {
            draw_puff(pixmap, p);
        }
        for b in &self.bursts {
            draw_burst(pixmap, b);
        }
        for d in &self.debris {
            draw_debris_cube(pixmap, d);
        }
        for w in &self.word_fx {
            if let (Some(meta), Some(path)) = (words::get(w.key), self.word_cache.get(w.key)) {
                draw_word(pixmap, w, meta, path);
            }
        }
    }
}

fn draw_burst(pixmap: &mut Pixmap, b: &Burst) {
    let k = clamp(b.t / b.life, 0.0, 1.0);
    let fade = 1.0 - ease_in(clamp((k - 0.52) / 0.48, 0.0, 1.0));
    let scale = ease_out(clamp(k / 0.30, 0.0, 1.0)) * 0.96 + 0.30 * k;
    let r = b.radius * scale;
    let is_flash = b.t < 0.055;

    let mut pb = PathBuilder::new();
    let count = b.spikes.len();
    for (i, &m) in b.spikes.iter().enumerate() {
        let a = b.rot + k * 0.22 + (i as f32 / count as f32) * TAU;
        let rr = r * m;
        let px = b.x + a.cos() * rr;
        let py = b.y + a.sin() * rr;
        if i == 0 {
            pb.move_to(px, py);
        } else {
            pb.line_to(px, py);
        }
    }
    pb.close();

    if let Some(star) = pb.finish() {
        let mut fill_paint = Paint::default();
        fill_paint.anti_alias = true;
        fill_paint.set_color(palette::with_alpha(
            if is_flash { palette::INK } else { palette::FILL },
            fade,
        ));
        pixmap.fill_path(&star, &fill_paint, FillRule::Winding, Transform::identity(), None);

        let mut stroke_paint = Paint::default();
        stroke_paint.anti_alias = true;
        stroke_paint.set_color(palette::with_alpha(
            if is_flash { palette::ACCENT } else { palette::LINE },
            fade,
        ));
        let stroke = Stroke {
            width: if is_flash { 3.2 } else { 2.4 },
            ..Stroke::default()
        };
        pixmap.stroke_path(&star, &stroke_paint, &stroke, Transform::identity(), None);
    }

    let ray_alpha = fade * (1.0 - k * 0.40);
    let mut ray_paint = Paint::default();
    ray_paint.anti_alias = true;
    ray_paint.set_color(palette::with_alpha(palette::ACCENT, ray_alpha));
    for &(a, l, w) in &b.rays {
        let r0 = r * 0.38;
        let r1 = r * l * (0.95 + k * 0.42);
        let mut rp = PathBuilder::new();
        rp.move_to(b.x + (a - w).cos() * r0, b.y + (a - w).sin() * r0);
        rp.line_to(b.x + a.cos() * r1, b.y + a.sin() * r1);
        rp.line_to(b.x + (a + w).cos() * r0, b.y + (a + w).sin() * r0);
        rp.close();
        if let Some(path) = rp.finish() {
            pixmap.fill_path(&path, &ray_paint, FillRule::Winding, Transform::identity(), None);
        }
    }
}

fn draw_debris_cube(pixmap: &mut Pixmap, d: &DebrisCube) {
    let k = clamp(d.t / d.life, 0.0, 1.0);
    let fade = 1.0 - ease_in(clamp((k - 0.58) / 0.42, 0.0, 1.0));
    let sz = d.size * (1.0 - k * 0.35);
    if sz < 1.5 || fade <= 0.02 {
        return;
    }
    let hs = sz * 0.5;
    let mut pb = PathBuilder::new();
    pb.move_to(-hs, -hs);
    pb.line_to(hs, -hs);
    pb.line_to(hs, hs);
    pb.line_to(-hs, hs);
    pb.close();
    let Some(rect) = pb.finish() else {
        return;
    };

    let ts = Transform::from_rotate(d.rot.to_degrees()).post_translate(d.x, d.y);

    // Base cel shadow face
    let mut base = Paint::default();
    base.anti_alias = true;
    base.set_color(palette::with_alpha(
        if d.accent { palette::ACCENT } else { palette::SHADE_DEEP },
        fade,
    ));
    pixmap.fill_path(&rect, &base, FillRule::Winding, ts, None);

    // Top-left bright cel facet
    let mut fpb = PathBuilder::new();
    fpb.move_to(-hs, -hs);
    fpb.line_to(hs, -hs);
    fpb.line_to(-hs, hs);
    fpb.close();
    if let Some(facet) = fpb.finish() {
        let mut lit = Paint::default();
        lit.anti_alias = true;
        lit.set_color(palette::with_alpha(palette::FILL, fade * 0.85));
        pixmap.fill_path(&facet, &lit, FillRule::Winding, ts, None);
    }

    // Crisp manga ink outline
    let mut stroke_paint = Paint::default();
    stroke_paint.anti_alias = true;
    stroke_paint.set_color(palette::with_alpha(palette::INK, fade));
    let stroke = Stroke {
        width: 1.6,
        ..Stroke::default()
    };
    pixmap.stroke_path(&rect, &stroke_paint, &stroke, ts, None);
}

fn draw_puff(pixmap: &mut Pixmap, p: &Puff) {
    let k = clamp(p.t / p.life, 0.0, 1.0);
    let grow = ease_back(clamp(p.t / 0.18, 0.0, 1.0));
    let die = 1.0 - ease_in(clamp((k - 0.50) / 0.50, 0.0, 1.0));
    if die <= 0.02 {
        return;
    }

    let cx = p.x + p.vx * ease_out(k) * p.life;
    let cy = p.y + p.vy * ease_out(k) * p.life;

    let mut pb = PathBuilder::new();
    for lobe in &p.lobes {
        let lx = cx + lobe.angle.cos() * lobe.dist * grow;
        let ly = cy + lobe.angle.sin() * lobe.dist * grow * 0.85;
        let lr = lobe.radius * grow * die;
        if lr > 0.5 {
            pb.push_circle(lx, ly, lr);
        }
    }
    let Some(cloud) = pb.finish() else {
        return;
    };

    let mut shade_paint = Paint::default();
    shade_paint.anti_alias = true;
    shade_paint.set_color(palette::with_alpha(palette::SHADE, die));
    pixmap.fill_path(&cloud, &shade_paint, FillRule::Winding, Transform::identity(), None);

    let mut fill_paint = Paint::default();
    fill_paint.anti_alias = true;
    fill_paint.set_color(palette::with_alpha(palette::FILL, die));
    pixmap.fill_path(
        &cloud,
        &fill_paint,
        FillRule::Winding,
        Transform::from_translate(-2.2, -2.8),
        None,
    );

    let mut line_paint = Paint::default();
    line_paint.anti_alias = true;
    line_paint.set_color(palette::with_alpha(palette::LINE, die));
    let stroke = Stroke {
        width: 2.0,
        ..Stroke::default()
    };
    pixmap.stroke_path(&cloud, &line_paint, &stroke, Transform::identity(), None);
}

fn draw_shunpo(pixmap: &mut Pixmap, s: &Shunpo) {
    let k = clamp(s.t / s.life, 0.0, 1.0);
    let fade = 1.0 - ease_in(k);
    for i in 0..3 {
        let frac = (i as f32 + 0.5) / 3.2;
        let gx = lerp(s.x0, s.x1, frac);
        let gy = lerp(s.y0, s.y1, frac);
        let alpha = fade * (0.32 + 0.26 * (i as f32 / 2.0));
        let mut paint = Paint::default();
        paint.anti_alias = true;
        paint.set_color(palette::with_alpha(
            if i == 2 {
                palette::ACCENT
            } else {
                palette::SHADE_DEEP
            },
            alpha,
        ));
        if let Some(rect) = rounded_rect(gx - s.w * 0.45, gy - s.h * 0.42, s.w * 0.9, s.h * 0.84, 10.0) {
            pixmap.fill_path(&rect, &paint, FillRule::Winding, Transform::identity(), None);
        }
    }
}

fn draw_word(pixmap: &mut Pixmap, w: &WordFx, meta: &words::SfxWord, path: &Path) {
    let k = clamp(w.t / w.life, 0.0, 1.0);
    let pop = ease_back(clamp(w.t / 0.13, 0.0, 1.0));
    let fade = 1.0 - ease_in(clamp((k - 0.64) / 0.36, 0.0, 1.0));
    if fade <= 0.01 {
        return;
    }

    let lift = -20.0 * ease_out(k);
    let sc = w.scale * (0.58 + 0.42 * pop) * (if w.t < 0.05 { 1.24 } else { 1.0 });

    let ts = Transform::from_translate(-meta.width * 0.5, -meta.height * 0.5)
        .post_scale(sc, sc)
        .post_rotate(w.angle.to_degrees())
        .post_translate(w.x, w.y + lift);

    let mut halo_paint = Paint::default();
    halo_paint.anti_alias = true;
    halo_paint.set_color(palette::with_alpha(palette::FILL, fade));
    let halo_stroke = Stroke {
        width: (6.0 / sc).clamp(8.0, 34.0),
        line_join: tiny_skia::LineJoin::Round,
        ..Stroke::default()
    };
    pixmap.stroke_path(path, &halo_paint, &halo_stroke, ts, None);

    let mut ink_paint = Paint::default();
    ink_paint.anti_alias = true;
    ink_paint.set_color(palette::with_alpha(
        if w.t < 0.045 {
            palette::ACCENT
        } else {
            palette::INK
        },
        fade,
    ));
    pixmap.fill_path(path, &ink_paint, FillRule::Winding, ts, None);
}

fn rounded_rect(x: f32, y: f32, w: f32, h: f32, r: f32) -> Option<Path> {
    let r = r.min(w * 0.5).min(h * 0.5);
    let mut pb = PathBuilder::new();
    pb.move_to(x + r, y);
    pb.line_to(x + w - r, y);
    pb.quad_to(x + w, y, x + w, y + r);
    pb.line_to(x + w, y + h - r);
    pb.quad_to(x + w, y + h, x + w - r, y + h);
    pb.line_to(x + r, y + h);
    pb.quad_to(x, y + h, x, y + h - r);
    pb.line_to(x, y + r);
    pb.quad_to(x, y, x + r, y);
    pb.close();
    pb.finish()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn engine_becomes_idle_after_effects_expire() {
        let mut fx = FxEngine::new();
        assert!(!fx.is_active());
        fx.spawn_click_impact(100.0, 100.0, 1.0, "zubaan");
        fx.spawn_shunpo(40.0, 100.0, 160.0, 100.0, 44.0, 44.0);
        assert!(fx.is_active());

        let mut pixmap = Pixmap::new(280, 220).unwrap();
        fx.tick(1.0 / 60.0);
        fx.draw(&mut pixmap);

        for _ in 0..90 {
            fx.tick(1.0 / 60.0);
        }
        assert!(!fx.is_active(), "all VFX including debris should expire and allow 0% idle CPU");
    }
}
