//! Truce.audio plugin integration - LV2/CLAP/VST3 tuner plugin.
//!
//! This module wraps Frequency's pitch detection for use as an audio plugin.
//! The plugin passes audio through unchanged and reports detected pitch,
//! confidence, and cents deviation via output meters and a GUI.

mod params;
mod state;

pub use params::{TunerParams, TunerParamsParamId};
pub use state::TunerDspState;

use crate::music::Note;
use std::sync::Arc;
use truce::core::editor::PluginContext;
use truce::prelude::*;
use truce_egui::theme::{HEADER_BG, HEADER_TEXT};
use truce_egui::EguiEditor;

use egui_plugin as egui;

const WINDOW_W: u32 = 420;
const WINDOW_H: u32 = 320;

/// Stateless plugin descriptor.
pub struct FrequencyTuner;

impl PluginLogic for FrequencyTuner {
    type Params = TunerParams;
    type DspState = TunerDspState;

    fn init(_params: &TunerParams, _cx: &InitContext) -> TunerDspState {
        TunerDspState::new()
    }

    fn reset(state: &mut TunerDspState, _params: &TunerParams, config: &AudioConfig) {
        state.reset(config.sample_rate as f32);
    }

    fn process(
        state: &mut TunerDspState,
        params: &TunerParams,
        buffer: &mut AudioBuffer,
        _events: &EventList,
        context: &mut ProcessContext,
    ) -> ProcessStatus {
        let a4 = params.reference_a4.read();
        let alpha = params.smoothing.read();

        // Pass-through: copy input to output, accumulate mono for analysis.
        let num_samples = buffer.num_samples();
        let channels = buffer.channels();
        for i in 0..num_samples {
            let mut mono_sum = 0.0_f32;
            for ch in 0..channels {
                let (inp, out) = buffer.io(ch);
                let s = inp[i];
                out[i] = s;
                mono_sum += s;
            }
            let mono = if channels > 0 {
                mono_sum / channels as f32
            } else {
                0.0
            };
            state.push_sample(mono);
        }

        state.maybe_analyze(context.sample_rate as f32, a4, alpha);

        // Publish meters.
        let snap = state.snapshot();
        context.set_meter(TunerParamsParamId::MeterFrequency, snap.frequency_hz);
        context.set_meter(TunerParamsParamId::MeterConfidence, snap.confidence);
        context.set_meter(TunerParamsParamId::MeterCents, snap.cents);
        context.set_meter(TunerParamsParamId::MeterRms, snap.rms);
        context.set_meter(
            TunerParamsParamId::MeterHasSignal,
            if snap.frequency_hz > 0.0 { 1.0 } else { 0.0 },
        );
        context.set_meter(TunerParamsParamId::MeterMidiNote, snap.midi_note);

        ProcessStatus::Normal
    }

    fn editor(params: Arc<TunerParams>) -> Box<dyn Editor> {
        EguiEditor::new(params, (WINDOW_W, WINDOW_H), tuner_ui)
            .with_visuals(truce_egui::theme::dark())
            .resizable(true)
            .min_size((360, 260))
            .max_size((900, 700))
            .into_editor()
    }
}

fn tuner_ui(ui: &mut egui::Ui, state: &PluginContext<TunerParams>) {
    use egui::{Align, Color32, Layout, RichText, Stroke, Vec2};

    // The tuner displays live meter data from the audio thread; request
    // periodic repaints so the UI updates even without mouse/keyboard input.
    ui.ctx()
        .request_repaint_after(std::time::Duration::from_millis(16));

    let bg = Color32::from_rgb(14, 17, 22);
    let panel = Color32::from_rgb(21, 25, 32);
    let track = Color32::from_rgb(38, 45, 56);
    let text = Color32::from_rgb(235, 240, 246);
    let dim = Color32::from_rgb(135, 148, 163);
    let green = Color32::from_rgb(57, 220, 132);
    let green_dim = Color32::from_rgb(25, 82, 56);
    let amber = Color32::from_rgb(255, 176, 46);

    egui::Panel::top("header")
        .exact_size(34.0)
        .frame(egui::Frame::NONE.fill(HEADER_BG))
        .show_inside(ui, |ui| {
            ui.horizontal_centered(|ui| {
                ui.add_space(12.0);
                ui.label(
                    RichText::new("FREQUENCY")
                        .size(15.0)
                        .color(HEADER_TEXT)
                        .strong(),
                );
                ui.label(RichText::new(" TUNER").size(10.0).color(green).strong());
            });
        });

    egui::CentralPanel::default()
        .frame(egui::Frame::central_panel(ui.style()).fill(bg).inner_margin(16.0))
        .show_inside(ui, |ui| {
            let freq = state.get_meter(TunerParamsParamId::MeterFrequency);
            let confidence = state.get_meter(TunerParamsParamId::MeterConfidence);
            let cents = state.get_meter(TunerParamsParamId::MeterCents);
            let rms = state.get_meter(TunerParamsParamId::MeterRms);
            let has_signal = state.get_meter(TunerParamsParamId::MeterHasSignal) > 0.5;
            let midi_note = state.get_meter(TunerParamsParamId::MeterMidiNote);

            let detected = if has_signal && freq > 0.0 {
                Some((freq, confidence, cents, midi_note as u8))
            } else {
                None
            };

            ui.vertical_centered(|ui| {
                ui.add_space(6.0);

                let (note_label, cents_display, accent) = if let Some((_f, _c, cents_val, midi)) = detected {
                    let note = Note::from_midi(midi.clamp(0, 127));
                    let accent = if cents_val.abs() <= 3.0 { green } else { amber };
                    (note.label(), Some(cents_val), accent)
                } else {
                    ("—".to_string(), None, dim)
                };

                ui.label(RichText::new(&note_label).size(72.0).strong().color(if detected.is_some() { text } else { track }));
                if let Some((f, _c, _, _)) = detected {
                    ui.label(RichText::new(format!("{f:.2} Hz")).size(20.0).color(dim));
                } else {
                    ui.label(RichText::new("No signal").size(20.0).color(dim));
                }

                ui.add_space(10.0);
                draw_meter(ui, cents_display, green, green_dim, amber, track);
                ui.add_space(8.0);

                let msg = match cents_display {
                    None => ("Play a steady note".to_string(), dim),
                    Some(c) if c.abs() <= 3.0 => (format!("In tune · {c:+.1} cents"), green),
                    Some(c) if c > 0.0 => (format!("Tune down · {c:+.1} cents"), amber),
                    Some(c) => (format!("Tune up · {c:+.1} cents"), amber),
                };
                ui.label(RichText::new(msg.0).size(22.0).strong().color(msg.1));

                ui.add_space(12.0);
                ui.horizontal(|ui| {
                    ui.label(RichText::new(format!("RMS: {rms:.4}")).size(11.0).color(dim));
                    ui.separator();
                    ui.label(RichText::new(format!("Confidence: {:.0}%", confidence * 100.0)).size(11.0).color(dim));
                });

                ui.add_space(10.0);
                ui.separator();
                ui.add_space(6.0);
                // A4 reference control
                ui.horizontal(|ui| {
                    ui.label(RichText::new("A4 Reference").size(12.0).color(dim));
                    let mut a4 = state.reference_a4.read();
                    let resp = ui.add(
                        egui::DragValue::new(&mut a4)
                            .range(415.0..=466.0)
                            .speed(0.1)
                            .suffix(" Hz"),
                    );
                    if resp.changed() {
                        // Write back via plugin context - normalized set
                        let norm = ((a4 - 415.0) / (466.0 - 415.0)) as f64;
                        state.automate(TunerParamsParamId::ReferenceA4, norm.clamp(0.0, 1.0));
                    }
                });

                let _ = accent;
                let _ = panel;
                let _ = Layout::left_to_right(Align::Center);
                let _ = Stroke::NONE;
                let _ = Vec2::ZERO;
            });
        });
}

fn draw_meter(
    ui: &mut egui::Ui,
    cents: Option<f32>,
    green: egui::Color32,
    green_dim: egui::Color32,
    amber: egui::Color32,
    track: egui::Color32,
) {
    use egui::{pos2, vec2, Align2, FontId, Rect, Sense, Stroke};

    let width = ui.available_width().max(280.0);
    let (rect, _response) = ui.allocate_exact_size(vec2(width, 90.0), Sense::hover());
    let painter = ui.painter_at(rect);

    let x_left = rect.left() + 28.0;
    let x_right = rect.right() - 28.0;
    let centre_x = (x_left + x_right) * 0.5;
    let baseline_y = rect.center().y + 10.0;
    let half_width = (x_right - x_left) * 0.5;
    let track_rect = Rect::from_min_max(pos2(x_left, baseline_y - 5.0), pos2(x_right, baseline_y + 5.0));
    painter.rect_filled(track_rect, 5.0, track);

    let x_for = |c: f32| centre_x + (c.clamp(-50.0, 50.0) / 50.0) * half_width;
    let zone_half = half_width * (3.0 / 50.0);
    let zone = Rect::from_min_max(
        pos2(centre_x - zone_half, baseline_y - 7.0),
        pos2(centre_x + zone_half, baseline_y + 7.0),
    );
    painter.rect_filled(zone, 4.0, green_dim);

    for tick in -50_i32..=50 {
        let x = x_for(tick as f32);
        let major = tick % 10 == 0;
        let medium = tick % 5 == 0;
        let height = if major { 20.0 } else if medium { 12.0 } else { 6.0 };
        let stroke = if major {
            Stroke::new(1.5f32, egui::Color32::from_rgb(120, 132, 146))
        } else {
            Stroke::new(1.0f32, egui::Color32::from_rgb(74, 84, 96))
        };
        painter.line_segment([pos2(x, baseline_y - height), pos2(x, baseline_y + height)], stroke);
        if major {
            painter.text(
                pos2(x, baseline_y + 26.0),
                Align2::CENTER_CENTER,
                tick.to_string(),
                FontId::proportional(11.0),
                egui::Color32::from_rgb(135, 148, 163),
            );
        }
    }

    painter.line_segment(
        [pos2(centre_x, baseline_y - 28.0), pos2(centre_x, baseline_y + 8.0)],
        Stroke::new(2.0f32, egui::Color32::from_rgb(235, 240, 246)),
    );

    if let Some(cents_val) = cents {
        let cents_val = cents_val.clamp(-50.0, 50.0);
        let x = x_for(cents_val);
        let colour = if cents_val.abs() <= 3.0 { green } else { amber };
        let tip = pos2(x, baseline_y - 26.0);
        let left = pos2(x - 8.0, baseline_y - 42.0);
        let right = pos2(x + 8.0, baseline_y - 42.0);
        painter.add(egui::Shape::convex_polygon(vec![tip, right, left], colour, Stroke::NONE));
        painter.line_segment([pos2(x, baseline_y - 24.0), pos2(x, baseline_y + 8.0)], Stroke::new(2.5f32, colour));
        painter.circle_filled(pos2(x, baseline_y), 5.0, colour);
    }
}

// Register plugin formats when built with truce features.
truce::plugin! {
    logic: FrequencyTuner,
    params: TunerParams,
}
