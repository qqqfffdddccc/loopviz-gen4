//! Таймлайн: темп, такт, фрагмент исходника и длительность ролика (порт timeline.ts).

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq)]
pub struct Fragment {
    pub start_sec: f32,
    pub end_sec: f32,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq)]
#[serde(tag = "mode", rename_all = "lowercase")]
pub enum Duration {
    Repeats { repeats: u32 },
    Seconds { seconds: f32 },
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq)]
pub struct Timeline {
    pub bpm: f32,
    pub beats_per_bar: u32,
    pub fragment: Fragment,
    pub snap_to_bars: bool,
    pub duration: Duration,
}

pub const DEFAULT_BPM: f32 = 120.0;

impl Default for Timeline {
    fn default() -> Self {
        let mut tl = Timeline {
            bpm: DEFAULT_BPM,
            beats_per_bar: 4,
            fragment: Fragment { start_sec: 0.0, end_sec: 0.0 },
            snap_to_bars: true,
            duration: Duration::Repeats { repeats: 1 },
        };
        tl.fragment.end_sec = tl.seconds_per_bar() * 4.0;
        tl
    }
}

impl Timeline {
    pub fn seconds_per_beat(&self) -> f32 {
        60.0 / self.bpm.max(1.0)
    }

    pub fn seconds_per_bar(&self) -> f32 {
        self.seconds_per_beat() * self.beats_per_bar.max(1) as f32
    }

    pub fn fragment_length(&self) -> f32 {
        (self.fragment.end_sec - self.fragment.start_sec).max(0.0)
    }

    pub fn fragment_bars(&self) -> f32 {
        self.fragment_length() / self.seconds_per_bar()
    }

    pub fn total_duration(&self) -> f32 {
        match self.duration {
            Duration::Repeats { repeats } => self.fragment_length() * repeats.max(1) as f32,
            Duration::Seconds { seconds } => seconds.max(0.0),
        }
    }

    /// Время ролика -> время исходника внутри фрагмента.
    pub fn source_time(&self, t: f32) -> f32 {
        let len = self.fragment_length();
        if len <= 0.0 {
            return self.fragment.start_sec;
        }
        self.fragment.start_sec + t.rem_euclid(len)
    }

    pub fn loop_time(&self, t: f32) -> f32 {
        self.source_time(t) - self.fragment.start_sec
    }

    /// Доли и такты от нуля исходника.
    pub fn beat_at_source(&self, source_sec: f32) -> f32 {
        source_sec / self.seconds_per_beat()
    }

    pub fn bar_at_source(&self, source_sec: f32) -> f32 {
        source_sec / self.seconds_per_bar()
    }

    /// Привязка времени исходника к ближайшей границе такта.
    pub fn snap(&self, sec: f32) -> f32 {
        if !self.snap_to_bars {
            return sec;
        }
        let bar = self.seconds_per_bar();
        (sec / bar).round() * bar
    }

    /// Фрагмент [a, b] с привязкой к тактам и ограничением длительностью файла.
    pub fn with_fragment(&self, a: f32, b: f32, file_duration: f32) -> Timeline {
        let (lo, hi) = if a <= b { (a, b) } else { (b, a) };
        let mut start = self.snap(lo).clamp(0.0, file_duration.max(0.0));
        let mut end = self.snap(hi).clamp(0.0, file_duration.max(0.0));
        if end - start < 1e-3 {
            let min = if self.snap_to_bars { self.seconds_per_bar() } else { 0.1 };
            end = (start + min).min(file_duration.max(min));
            start = (end - min).max(0.0);
        }
        Timeline { fragment: Fragment { start_sec: start, end_sec: end }, ..*self }
    }
}
