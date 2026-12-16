//! VHS.M: native After Effects wrapper around the NTSCRT processing engine.
mod ae_glue;
mod presets;

// Shader assets are embedded into the AEX so the plugin is a single-file install.
include!(concat!(env!("OUT_DIR"), "/shader_assets.rs"));
