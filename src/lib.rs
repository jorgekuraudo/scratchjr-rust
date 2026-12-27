//! Faithful, UI-independent Rust port of ScratchJr's core model and runtime.
//!
//! The crate is split so the programming language and execution engine can be
//! tested and reused without any windowing code:
//!
//! * [`blocks`] – block definitions, arguments and palettes
//! * [`model`] – projects, pages, sprites and the original JSON codec
//! * [`engine`] – concurrent script runtime and every block primitive
//! * [`storage`] – local persistence and `.sjr` import/export
//! * [`assets`] – bundled asset catalogue and SVG rasterisation
//! * [`audio`] / [`record`] – playback and microphone capture

// Immediate-mode drawing helpers pass explicit geometry coordinates; grouping
// them into structs would add indirection without improving clarity.
#![allow(clippy::too_many_arguments)]

pub mod app;
pub mod assets;
pub mod audio;
pub mod blocks;
pub mod camera;
pub mod engine;
pub mod model;
pub mod record;
pub mod storage;
pub mod thumbnail;
