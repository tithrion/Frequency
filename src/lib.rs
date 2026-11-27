//! Frequency — a fast, accurate, cross-platform musical instrument tuner.
//!
//! The crate is split into four layers:
//!
//! * [`audio`] — CPAL capture, host/device discovery and the lock-free sample feed.
//! * [`dsp`] — pitch detection (YIN, McLeod Pitch Method and an FFT fallback).
//! * [`config`] — persisted settings and instrument profiles (TOML).
//! * [`gui`] — the egui/eframe front end.
//!
//! [`music`] contains the small amount of music theory shared by all layers.
//!
//! When built with one of the `clap`, `vst3`, or `lv2` features, the crate
//! also exports a truce.audio plugin that passes audio through and reports
//! detected pitch for use in DAWs and LV2 hosts.

pub mod audio;
pub mod config;
pub mod dsp;
pub mod gui;
pub mod music;

#[cfg(any(feature = "clap", feature = "vst3", feature = "lv2"))]
pub mod plugin;
