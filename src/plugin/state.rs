//! DSP state for the tuner plugin.
//!
//! Accumulates host audio buffers and periodically runs pitch detection.
//! Designed for real-time safety: fixed-capacity buffers, no allocations
//! after initialization/reset, no locks.

use crate::dsp::pitch;
use crate::music::{self, Note};

const MAX_BUFFER: usize = 16_384;
const MIN_WINDOW: usize = 128;
const DEFAULT_WINDOW: usize = 4096;
const ANALYSIS_HOP: usize = 1024; // analyze every ~21ms at 48kHz
const SIGNAL_LOST_BLOCKS: u32 = 20; // ~400ms at 48kHz/1024

/// Snapshot published to meters/UI.
#[derive(Clone, Copy, Debug, Default)]
pub struct TunerSnapshot {
    pub frequency_hz: f32,
    pub confidence: f32,
    pub cents: f32,
    pub rms: f32,
    pub midi_note: f32,
}

/// Mutable DSP state owned by the truce shell.
pub struct TunerDspState {
    ring: Vec<f32>,
    write_pos: usize,
    filled: usize,
    samples_since_analysis: usize,
    sample_rate: f32,
    smoothed_hz: Option<f32>,
    last_signal_blocks: u32,
    blocks_since_signal: u32,
    snapshot: TunerSnapshot,
    // Reusable analysis window to avoid allocation in process.
    analysis_window: Vec<f32>,
}

impl Default for TunerDspState {
    fn default() -> Self {
        Self::new()
    }
}

impl TunerDspState {
    pub fn new() -> Self {
        Self {
            ring: vec![0.0; MAX_BUFFER],
            write_pos: 0,
            filled: 0,
            samples_since_analysis: 0,
            sample_rate: 48_000.0,
            smoothed_hz: None,
            last_signal_blocks: 0,
            blocks_since_signal: SIGNAL_LOST_BLOCKS,
            snapshot: TunerSnapshot::default(),
            analysis_window: vec![0.0; DEFAULT_WINDOW],
        }
    }

    pub fn reset(&mut self, sample_rate: f32) {
        self.ring.fill(0.0);
        self.write_pos = 0;
        self.filled = 0;
        self.samples_since_analysis = 0;
        self.sample_rate = if sample_rate.is_finite() && sample_rate > 0.0 {
            sample_rate
        } else {
            48_000.0
        };
        self.smoothed_hz = None;
        self.blocks_since_signal = SIGNAL_LOST_BLOCKS;
        self.snapshot = TunerSnapshot::default();
    }

    #[inline]
    pub fn push_sample(&mut self, sample: f32) {
        self.ring[self.write_pos] = sample;
        self.write_pos = (self.write_pos + 1) % MAX_BUFFER;
        if self.filled < MAX_BUFFER {
            self.filled += 1;
        }
        self.samples_since_analysis += 1;
    }

    pub fn snapshot(&self) -> TunerSnapshot {
        self.snapshot
    }

    pub fn maybe_analyze(&mut self, sample_rate: f32, a4: f32, alpha: f32) {
        if sample_rate.is_finite() && sample_rate > 0.0 {
            self.sample_rate = sample_rate;
        }
        self.blocks_since_signal = self.blocks_since_signal.saturating_add(1);

        if self.samples_since_analysis < ANALYSIS_HOP || self.filled < MIN_WINDOW {
            return;
        }
        self.samples_since_analysis = 0;

        let window_size = DEFAULT_WINDOW.min(self.filled).max(MIN_WINDOW);
        if self.analysis_window.len() != window_size {
            // Should be rare (only if filled < DEFAULT_WINDOW initially); keep RT-safe by
            // only resizing to smaller/equal or preallocated max. We preallocated DEFAULT_WINDOW.
            if window_size <= self.analysis_window.capacity() {
                self.analysis_window.resize(window_size, 0.0);
            }
        }
        let len = self.analysis_window.len().min(window_size);
        // Copy newest `len` samples from ring into analysis_window.
        let start = (self.write_pos + MAX_BUFFER - len) % MAX_BUFFER;
        for i in 0..len {
            self.analysis_window[i] = self.ring[(start + i) % MAX_BUFFER];
        }

        let window = &self.analysis_window[..len];
        let rms = pitch::rms(window);
        let estimate = if rms >= 0.001 {
            pitch::detect(window, self.sample_rate)
        } else {
            None
        };

        if let Some(est) = estimate {
            let prev = self.smoothed_hz.unwrap_or(est.frequency);
            let jump = music::cents_between(est.frequency, prev).abs() > 100.0;
            let a = if jump { 1.0 } else { alpha.clamp(0.05, 0.5) };
            let smoothed = a * est.frequency + (1.0 - a) * prev;
            self.smoothed_hz = Some(smoothed);
            self.blocks_since_signal = 0;

            let note = Note::nearest(smoothed, a4.clamp(415.0, 466.0))
                .unwrap_or_else(|| Note::from_midi(69));
            let target_hz = note.frequency(a4.clamp(415.0, 466.0));
            let cents = music::cents_between(smoothed, target_hz).clamp(-50.0, 50.0);

            self.snapshot = TunerSnapshot {
                frequency_hz: smoothed,
                confidence: est.confidence.clamp(0.0, 1.0),
                cents,
                rms,
                midi_note: note.midi() as f32,
            };
            let _ = est.method; // available for future display
        } else {
            if rms < 0.001 || self.blocks_since_signal >= SIGNAL_LOST_BLOCKS {
                self.smoothed_hz = None;
                self.snapshot = TunerSnapshot {
                    frequency_hz: 0.0,
                    confidence: 0.0,
                    cents: 0.0,
                    rms,
                    midi_note: 0.0,
                };
            } else if let Some(hz) = self.smoothed_hz {
                // Keep smoothed value briefly during gaps.
                let a4c = a4.clamp(415.0, 466.0);
                let note = Note::nearest(hz, a4c).unwrap_or_else(|| Note::from_midi(69));
                let target_hz = note.frequency(a4c);
                let cents = music::cents_between(hz, target_hz).clamp(-50.0, 50.0);
                self.snapshot.frequency_hz = hz;
                self.snapshot.cents = cents;
                self.snapshot.rms = rms;
                self.snapshot.confidence *= 0.95;
                self.snapshot.midi_note = note.midi() as f32;
            }
        }

        let _ = self.last_signal_blocks;
    }
}
