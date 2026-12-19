//! # lumina-ui
//!
//! Desktop interface for **Lumina Player**, built with GPUI 0.3 and
//! gpui-component 1.0:
//!
//! * [`PlayerView`] – root view wiring the core controller, backend event pump
//!   and all UI surfaces together.
//! * [`video_canvas`] – custom GPUI canvas presenting BGRA frames via
//!   `RenderImage` with strict `window.drop_image` cleanup and debounced
//!   viewport resize reporting.
//! * [`audio_view`] – audio-only now-playing view with embedded artwork.
//! * [`controls`] – IINA-style dark borderless HUD, auto-hide, menus.
//! * [`stats_overlay`] – `I`-key media/hardware diagnostics.
//! * [`osd`] – lightweight feedback toast.
//! * [`sidebar`] – collapsible Playlist / History drawer following the system
//!   light/dark theme.
//! * [`keymap`] – GPUI actions and keybindings.
//! * [`modals`] – Open URL, playlist naming and Settings overlay modals.

pub mod audio_view;
pub mod capabilities;
pub mod context_menu;
pub mod controls;
// --- Video Crop, Export & Danmaku ---
pub mod danmaku_overlay;
pub mod gestures;
pub mod i18n;
pub mod keymap;
// --- Audio Visuals, Tags & Groups ---
pub mod library_grid;
pub mod library_groups;
pub mod lyrics_bar;
pub mod mini_player;
pub mod modals;
pub mod osd;
pub mod player;
pub mod sidebar;
pub mod stats_overlay;
pub mod theme;
pub mod theme_tokens;
// --- Subtitle Study Tools ---
pub mod transcript_panel;
pub mod video_canvas;
// --- Audio Visuals, Tags & Groups ---
pub mod visualizer_view;
mod window_visibility;

pub use player::{MenuKind, PlayerView};
pub use sidebar::SidebarTab;
