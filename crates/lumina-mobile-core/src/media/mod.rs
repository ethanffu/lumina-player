//! Pure media contracts shared by desktop and mobile playback backends.
//!
//! Everything in this module is UI-framework and playback-engine independent:
//! frame exchange, thumbnail DTO/helpers and video-probe DTOs can be moved
//! into this crate without pulling GPUI, libmpv or `lumina-core` along.

pub mod frame;
pub mod probe;
pub mod thumbnail;
