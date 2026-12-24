//! Parsers for IL-2 1946 asset formats. Specifications live in `docs/formats/`.

pub mod ascii_bits;
pub mod binsect;
pub mod finger;
pub mod him;
pub mod imf;
pub mod map;
pub mod mat;
pub mod mission;
pub mod mission_doc;
pub mod msh;
pub mod ntrk;
pub mod ntrk_interp;
pub mod ntrk_msg;
pub mod ntrk_play;
pub mod ntrk_traffic;
pub mod properties;
pub mod sectfile;
pub mod statics;
pub mod tga;
pub mod water_mask;

pub use binsect::{RowFile, RowSection, Value};
pub use sectfile::{SectFile, Section};
