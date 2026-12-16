//! Тема: акцент в OKLCH, бумага, чернила, свечение (порт theme.ts и theme-presets.ts). Цвета в линейном RGB.

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq)]
pub struct Oklch {
    pub l: f32,
    pub c: f32,
    pub h: f32,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq)]
pub struct ThemeSettings {
    pub accent: Oklch,
    /// 0..1: насколько бумага и чернила окрашены акцентом.
    pub paper_tint: f32,
    /// 0..1: сила свечения.
    pub glow: f32,
}

/// Готовая тема для модулей: всё в линейном RGB.
#[derive(Clone, Copy, Debug, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Theme {
    pub bg: [f32; 3],
    pub ink: [f32; 3],
    pub accent: [f32; 3],
    pub accent_glow: [f32; 3],
    pub grain: f32,
    pub glow: f32,
}

pub struct ThemePreset {
    pub id: &'static str,
    pub name: &'static str,
    pub settings: ThemeSettings,
}

const fn preset(id: &'static str, name: &'static str, l: f32, c: f32, h: f32, paper_tint: f32, glow: f32) -> ThemePreset {
    ThemePreset { id, name, settings: ThemeSettings { accent: Oklch { l, c, h }, paper_tint, glow } }
}

pub const THEME_PRESETS: [ThemePreset; 7] = [
    preset("sky", "SKY", 0.78, 0.09, 235.0, 0.8, 0.7),
    preset("ember", "EMBER", 0.7, 0.19, 40.0, 0.5, 0.6),
    preset("rose", "ROSE", 0.72, 0.16, 5.0, 0.6, 0.6),
    preset("ultramarine", "ULTRAMARINE", 0.5, 0.22, 265.0, 0.5, 0.7),
    preset("moss", "MOSS", 0.64, 0.14, 135.0, 0.5, 0.5),
    preset("amber", "AMBER", 0.82, 0.16, 78.0, 0.6, 0.6),
    preset("graphite-mono", "GRAPHITE MONO", 0.32, 0.006, 60.0, 0.0, 0.2),
];

pub const DEFAULT_PRESET: &str = "ember";
pub const DEFAULT_GRAIN: f32 = 0.5;

const PAPER_L: f32 = 0.968;
const PAPER_CHROMA_MAX: f32 = 0.016;
const INK_L: f32 = 0.255;
const INK_CHROMA_MIN: f32 = 0.004;
const INK_CHROMA_MAX: f32 = 0.02;

impl Default for ThemeSettings {
    fn default() -> Self {
        THEME_PRESETS.iter().find(|p| p.id == DEFAULT_PRESET).unwrap().settings
    }
}

impl ThemeSettings {
    pub fn matching_preset(&self) -> Option<&'static ThemePreset> {
        THEME_PRESETS.iter().find(|p| p.settings == *self)
    }

    pub fn build(&self) -> Theme {
        let tint = self.paper_tint.clamp(0.0, 1.0);
        let glow = self.glow.clamp(0.0, 1.0);
        let hue = self.accent.h.rem_euclid(360.0);
        let chroma_scale = (self.accent.c / 0.08).min(1.0);
        let base = clamp_to_gamut(Oklch { l: self.accent.l.clamp(0.0, 1.0), c: self.accent.c.max(0.0), h: hue });
        let glow_color = clamp_to_gamut(Oklch { l: (base.l + 0.07 + 0.09 * glow).min(0.96), c: base.c * (1.05 + 0.3 * glow), h: base.h });
        Theme {
            bg: oklch_to_linear(Oklch { l: PAPER_L, c: PAPER_CHROMA_MAX * tint * chroma_scale, h: hue }),
            ink: oklch_to_linear(Oklch { l: INK_L, c: INK_CHROMA_MIN + (INK_CHROMA_MAX - INK_CHROMA_MIN) * tint * chroma_scale, h: hue }),
            accent: oklch_to_linear(base),
            accent_glow: oklch_to_linear(glow_color),
            grain: DEFAULT_GRAIN,
            glow,
        }
    }
}

fn oklch_raw(c: Oklch) -> [f32; 3] {
    let h = c.h.to_radians();
    let (a, b) = (c.c * h.cos(), c.c * h.sin());
    let l_ = c.l + 0.396_337_78 * a + 0.215_803_76 * b;
    let m_ = c.l - 0.105_561_346 * a - 0.063_854_17 * b;
    let s_ = c.l - 0.089_484_18 * a - 1.291_485_5 * b;
    let (l3, m3, s3) = (l_ * l_ * l_, m_ * m_ * m_, s_ * s_ * s_);
    [
        4.076_741_7 * l3 - 3.307_711_6 * m3 + 0.230_969_94 * s3,
        -1.268_438 * l3 + 2.609_757_4 * m3 - 0.341_319_4 * s3,
        -0.004_196_086_3 * l3 - 0.703_418_6 * m3 + 1.707_614_7 * s3,
    ]
}

fn in_gamut(rgb: [f32; 3]) -> bool {
    rgb.iter().all(|v| (-1e-4..=1.0 + 1e-4).contains(v))
}

/// Наибольшая chroma при тех же L и H в пределах sRGB (clampToGamut).
pub fn clamp_to_gamut(c: Oklch) -> Oklch {
    if in_gamut(oklch_raw(c)) {
        return c;
    }
    let (mut lo, mut hi) = (0.0f32, c.c);
    for _ in 0..24 {
        let mid = 0.5 * (lo + hi);
        if in_gamut(oklch_raw(Oklch { c: mid, ..c })) {
            lo = mid
        } else {
            hi = mid
        }
    }
    Oklch { c: lo, ..c }
}

pub fn oklch_to_linear(c: Oklch) -> [f32; 3] {
    oklch_raw(clamp_to_gamut(c)).map(|v| v.clamp(0.0, 1.0))
}

pub fn linear_to_srgb(c: f32) -> f32 {
    let c = c.clamp(0.0, 1.0);
    if c <= 0.003_130_8 { c * 12.92 } else { 1.055 * c.powf(1.0 / 2.4) - 0.055 }
}

pub fn srgb_to_linear(c: f32) -> f32 {
    if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) }
}

/// Линейный RGB -> OKLCH (для полей цвета в интерфейсе).
pub fn linear_to_oklch(rgb: [f32; 3]) -> Oklch {
    let [r, g, b] = rgb;
    let l = 0.412_221_47 * r + 0.536_332_55 * g + 0.051_445_99 * b;
    let m = 0.211_903_5 * r + 0.680_699_5 * g + 0.107_396_96 * b;
    let s = 0.088_302_46 * r + 0.281_718_85 * g + 0.629_978_7 * b;
    let (l_, m_, s_) = (l.cbrt(), m.cbrt(), s.cbrt());
    let ll = 0.210_454_26 * l_ + 0.793_617_8 * m_ - 0.004_072_047 * s_;
    let a = 1.977_998_5 * l_ - 2.428_592_2 * m_ + 0.450_593_7 * s_;
    let bb = 0.025_904_037 * l_ + 0.782_771_77 * m_ - 0.808_675_77 * s_;
    Oklch { l: ll, c: (a * a + bb * bb).sqrt(), h: bb.atan2(a).to_degrees().rem_euclid(360.0) }
}
