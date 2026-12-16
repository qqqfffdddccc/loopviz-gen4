//! Настройки пост-обработки (порт post-settings.ts).

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq)]
pub struct SlotGlow {
    pub hero: f32,
    pub midi: f32,
    pub wave: f32,
    pub overlay: f32,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq)]
pub struct PostSettings {
    pub grain: f32,
    /// 0..1: от мелкого плёночного к крупному мягкому.
    pub grain_size: f32,
    pub vignette: f32,
    pub bloom_strength: f32,
    /// 0..1: от тугого ореола к широкому.
    pub bloom_radius: f32,
    pub slot_glow: SlotGlow,
}

impl Default for PostSettings {
    fn default() -> Self {
        PostSettings {
            grain: 0.3,
            grain_size: 0.2,
            vignette: 0.35,
            bloom_strength: 0.7,
            bloom_radius: 0.45,
            slot_glow: SlotGlow { hero: 0.9, midi: 0.6, wave: 0.5, overlay: 0.0 },
        }
    }
}

impl SlotGlow {
    pub fn get(&self, slot: crate::layout::Slot) -> f32 {
        use crate::layout::Slot::*;
        match slot {
            Hero => self.hero,
            Midi => self.midi,
            Wave => self.wave,
            Overlay => self.overlay,
        }
    }

    pub fn set(&mut self, slot: crate::layout::Slot, v: f32) {
        use crate::layout::Slot::*;
        let v = v.clamp(0.0, 1.0);
        match slot {
            Hero => self.hero = v,
            Midi => self.midi = v,
            Wave => self.wave = v,
            Overlay => self.overlay = v,
        }
    }
}
