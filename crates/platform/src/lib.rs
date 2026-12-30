//! Everything the shell asks of Windows, one module per feature.
//!
//! Slow or blocking calls run on worker threads and report back through a `Post` closure.
//! Nothing here knows about the interface.
pub mod agents;
pub mod air;
pub mod apps;
pub mod audio;
pub mod bin;
pub mod bubble;
pub mod cast;
pub mod clicks;
pub mod clipboard;
pub mod commands;
pub mod deck;
pub mod desktops;
pub mod downloads;
pub mod ease;
pub mod files;
pub mod gpu;
pub mod grab;
pub mod image;
pub mod jumps;
pub mod keys;
pub mod language;
pub mod media;
pub mod menus;
pub mod names;
pub mod net;
pub mod night;
pub mod notify;
pub mod ocr;
pub mod pad;
pub mod power;
pub mod privacy;
pub mod project;
pub mod record;
pub mod shows;
pub mod sign;
pub mod speech;
pub mod sqlite;
pub mod stats;
pub mod taskbar;
pub mod thumbs;
pub mod tray;
pub mod usb;
pub mod util;
pub mod wallpaper;
pub mod web;
pub mod wins;

use std::sync::Arc;

/// How a worker thread reports back.
pub type Post<T> = Arc<dyn Fn(T) + Send + Sync>;

pub use windows::core::{Error, Result};
