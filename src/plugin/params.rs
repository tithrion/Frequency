//! Plugin parameters and meters for the Frequency tuner.

use truce::prelude::*;

/// Tuner plugin parameters.
///
/// `reference_a4` and `smoothing` are automatable/user-editable params.
/// The remaining `#[meter]` fields are read-only outputs published by the
/// DSP process callback for the GUI/host to display.
#[derive(Params)]
pub struct TunerParams {
    /// Reference pitch for A4 in Hz (415-466).
    #[param(name = "A4 Reference", range = "linear(415, 466)", unit = "Hz", default = 440.0)]
    pub reference_a4: FloatParam,

    /// Smoothing coefficient (EMA alpha). Lower = steadier, higher = faster.
    #[param(name = "Smoothing", range = "linear(0.05, 0.5)", default = 0.25)]
    pub smoothing: FloatParam,

    /// Detected frequency in Hz (0 when no signal).
    #[meter(name = "Frequency")]
    pub meter_frequency: MeterSlot,

    /// Detection confidence 0..1.
    #[meter(name = "Confidence")]
    pub meter_confidence: MeterSlot,

    /// Cents deviation from nearest target (-50..50, 0 when no signal).
    #[meter(name = "Cents")]
    pub meter_cents: MeterSlot,

    /// RMS level of analyzed window.
    #[meter(name = "RMS")]
    pub meter_rms: MeterSlot,

    /// 1.0 when a signal is detected, 0.0 otherwise.
    #[meter(name = "Has Signal")]
    pub meter_has_signal: MeterSlot,

    /// Nearest MIDI note number (0-127), 0 when no signal.
    #[meter(name = "MIDI Note")]
    pub meter_midi_note: MeterSlot,
}
