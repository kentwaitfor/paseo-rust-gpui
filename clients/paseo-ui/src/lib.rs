//! The clients' interface, the same on every target.
//!
//! It draws and reacts, and knows neither the network nor the system it runs on. What is written
//! after Paseo keeps Paseo's names, so that both can be compared.

pub mod ago;
pub mod alert;
pub mod button;
pub mod capped;
pub mod card;
pub mod clamped;
pub mod color;
pub mod content;
pub mod control;
pub mod curve;
pub mod device;
pub mod download;
pub mod dragging;
pub mod drop_zone;
pub mod dropdown;
pub mod elapsed;
pub mod file_actions;
pub mod file_icon;
pub mod file_menu;
pub mod find_bar;
pub mod floating;
pub mod font;
pub mod footer;
pub mod form;
pub mod grab;
pub mod host_badge;
pub mod host_icon;
pub mod hover_card;
pub mod icon;
pub mod layout;
pub mod leaving;
pub mod lightbox;
pub mod loader;
pub mod logo;
#[cfg(all(feature = "measure", not(target_family = "wasm")))]
mod measure;
pub mod menu;
pub mod metrics;
pub mod names;
pub mod overlay;
pub mod picker;
pub mod pill;
pub mod pointer;
pub mod popover;
mod popup;
pub mod project_tile;
pub mod provider_icon;
pub mod question;
mod quitting;
pub mod rail;
pub mod rename;
pub mod reorder;
pub mod scrollbar;
pub mod scroller;
pub mod search_field;
pub mod segments;
pub mod sheet;
pub mod shell;
pub mod shortcut;
pub mod shortcuts;
pub mod side_card;
mod sidebar;
mod slide;
pub mod slider;
mod speed;
mod startup;
pub mod storage;
mod swipe;
pub mod switch;
pub mod system_view;
pub mod task;
pub mod text_button;
pub mod text_field;
pub mod theme;
pub mod tight;
pub mod toast;
pub mod toolbar;
pub mod tree;
mod welcome;
pub mod window_buttons;
pub mod zoom;

#[cfg(feature = "driver")]
pub mod driver;
