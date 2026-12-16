//! Раскладка зон кадра по вертикали, растушёвка краёв и правка раскладки (порт layout*.ts).

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq, Hash)]
#[serde(rename_all = "lowercase")]
pub enum Slot {
    Hero,
    Midi,
    Wave,
    Overlay,
}

impl Slot {
    pub const ALL: [Slot; 4] = [Slot::Hero, Slot::Midi, Slot::Wave, Slot::Overlay];
    pub const ZONES: [Slot; 3] = [Slot::Hero, Slot::Midi, Slot::Wave];

    pub fn id(self) -> &'static str {
        match self {
            Slot::Hero => "hero",
            Slot::Midi => "midi",
            Slot::Wave => "wave",
            Slot::Overlay => "overlay",
        }
    }

    pub fn from_id(id: &str) -> Option<Slot> {
        Slot::ALL.into_iter().find(|s| s.id() == id)
    }

    pub fn label(self) -> &'static str {
        match self {
            Slot::Hero => "АНИМАЦИЯ",
            Slot::Midi => "MIDI",
            Slot::Wave => "ВОЛНА",
            Slot::Overlay => "ТЕКСТ",
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Layout {
    /// Порядок зон сверху вниз (всегда все три).
    pub order: Vec<Slot>,
    /// Доли в порядке `order`.
    pub ratios: Vec<f32>,
    pub hidden: Vec<Slot>,
}

impl Default for Layout {
    fn default() -> Self {
        Layout { order: Slot::ZONES.to_vec(), ratios: vec![0.5, 0.3, 0.2], hidden: vec![] }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

#[derive(Clone, Copy, Debug)]
pub struct SlotRect {
    pub slot: Slot,
    pub rect: Rect,
}

pub const DEFAULT_FEATHER: f32 = 0.06;
pub const MAX_FEATHER: f32 = 0.25;
pub const MIN_ZONE_SHARE: f32 = 0.1;

pub struct LayoutPreset {
    pub id: &'static str,
    pub name: &'static str,
    pub order: [Slot; 3],
    pub ratios: [f32; 3],
    pub hidden: &'static [Slot],
}

pub const LAYOUT_PRESETS: [LayoutPreset; 4] = [
    LayoutPreset { id: "classic", name: "КЛАССИКА", order: [Slot::Hero, Slot::Midi, Slot::Wave], ratios: [0.5, 0.3, 0.2], hidden: &[] },
    LayoutPreset { id: "big-hero", name: "БОЛЬШОЙ ГЕРОЙ", order: [Slot::Hero, Slot::Midi, Slot::Wave], ratios: [0.65, 0.2, 0.15], hidden: &[] },
    LayoutPreset { id: "no-midi", name: "БЕЗ MIDI", order: [Slot::Hero, Slot::Midi, Slot::Wave], ratios: [0.7, 0.2, 0.3], hidden: &[Slot::Midi] },
    LayoutPreset { id: "notes-top", name: "НОТЫ СВЕРХУ", order: [Slot::Midi, Slot::Hero, Slot::Wave], ratios: [0.25, 0.55, 0.2], hidden: &[] },
];

impl LayoutPreset {
    pub fn layout(&self) -> Layout {
        Layout { order: self.order.to_vec(), ratios: self.ratios.to_vec(), hidden: self.hidden.to_vec() }
    }
}

impl Layout {
    /// Видимые зоны сверху вниз с долями, в сумме 1.
    pub fn visible_shares(&self) -> Vec<(Slot, usize, f32)> {
        let visible: Vec<(Slot, usize, f32)> = self
            .order
            .iter()
            .enumerate()
            .filter(|(_, s)| !self.hidden.contains(s))
            .map(|(i, s)| (*s, i, self.ratios.get(i).copied().unwrap_or(0.0).max(0.0)))
            .collect();
        let total: f32 = visible.iter().map(|v| v.2).sum();
        let n = visible.len().max(1) as f32;
        visible.into_iter().map(|(s, i, r)| (s, i, if total > 0.0 { r / total } else { 1.0 / n })).collect()
    }

    /// Прямоугольники видимых зон; границы округлены до пикселей.
    pub fn slot_rects(&self, width: f32, height: f32, gap: f32) -> Vec<SlotRect> {
        let shares = self.visible_shares();
        let n = shares.len();
        let free = (height - gap * n.saturating_sub(1) as f32).max(0.0);
        let (mut cursor, mut acc) = (0.0f32, 0.0f32);
        shares
            .iter()
            .enumerate()
            .map(|(i, (slot, _, share))| {
                acc += share;
                let top = (cursor + i as f32 * gap).round();
                let bottom = if i == n - 1 { height.round() } else { (acc * free + i as f32 * gap).round() };
                cursor = acc * free;
                SlotRect { slot: *slot, rect: Rect { x: 0.0, y: top, w: width, h: (bottom - top).max(0.0) } }
            })
            .collect()
    }

    /// Растушёвка (верх, низ) для зон: только края, обращённые к соседям.
    pub fn feathers(rects: &[SlotRect], feather: f32) -> Vec<(Slot, f32, f32)> {
        let amount = feather.clamp(0.0, MAX_FEATHER);
        rects
            .iter()
            .enumerate()
            .map(|(i, r)| {
                let top = if i > 0 && r.rect.h > 0.0 { amount } else { 0.0 };
                let bottom = if i + 1 < rects.len() && r.rect.h > 0.0 { amount } else { 0.0 };
                (r.slot, top, bottom)
            })
            .collect()
    }

    /// Новая доля верхней зоны пары; нижняя забирает остаток, сумма пары сохраняется.
    pub fn with_split(&self, upper: Slot, lower: Slot, upper_share: f32) -> Layout {
        let shares = self.visible_shares();
        let (Some(a), Some(b)) = (shares.iter().find(|z| z.0 == upper), shares.iter().find(|z| z.0 == lower)) else {
            return self.clone();
        };
        let pair = a.2 + b.2;
        let min = MIN_ZONE_SHARE.min(pair / 2.0);
        let next = upper_share.clamp(min, pair - min);
        let unit: f32 = self.order.iter().zip(&self.ratios).filter(|(s, _)| !self.hidden.contains(s)).map(|(_, r)| r.max(0.0)).sum();
        let unit = if unit > 0.0 { unit } else { 1.0 };
        let mut ratios = self.ratios.clone();
        for (slot, idx, share) in &shares {
            let s = if *slot == upper { next } else if *slot == lower { pair - next } else { *share };
            ratios[*idx] = s * unit;
        }
        Layout { ratios, ..self.clone() }
    }

    /// Переставляет зону вместе с её долей.
    pub fn move_zone(&self, from: usize, to: usize) -> Layout {
        let last = self.order.len().saturating_sub(1);
        if from > last || to > last || from == to {
            return self.clone();
        }
        let mut order = self.order.clone();
        let mut ratios = self.ratios.clone();
        let z = order.remove(from);
        let r = ratios.remove(from);
        order.insert(to, z);
        ratios.insert(to, r);
        Layout { order, ratios, hidden: self.hidden.clone() }
    }

    pub fn with_hidden(&self, zone: Slot, hidden: bool) -> Layout {
        let mut h: Vec<Slot> = self.hidden.iter().copied().filter(|z| *z != zone).collect();
        if hidden {
            h.push(zone);
        }
        Layout { hidden: h, ..self.clone() }
    }

    pub fn matches(&self, preset: &LayoutPreset) -> bool {
        let other = preset.layout();
        let same_hidden = self.hidden.len() == other.hidden.len() && self.hidden.iter().all(|z| other.hidden.contains(z));
        let (a, b) = (self.visible_shares(), other.visible_shares());
        same_hidden && a.len() == b.len() && a.iter().zip(&b).all(|(x, y)| x.0 == y.0 && (x.2 - y.2).abs() < 0.01)
    }
}
