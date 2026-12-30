//! Everything the shell decides without asking Windows. All of it is unit-tested.
pub mod agents;
pub mod calc;
pub mod cities;
pub mod codes;
pub mod command;
pub mod config;
pub mod date;
pub mod deck;
pub mod desk;
pub mod downloads;
pub mod edit;
pub mod emoji;
pub mod feeds;
pub mod gif;
pub mod groups;
pub mod ics;
pub mod jumps;
pub mod layout;
pub mod names;
pub mod pad;
pub mod quickadd;
pub mod release;
pub mod removal;
pub mod search;
pub mod secrets;
pub mod shows;
pub mod stash;
pub mod store;
pub mod tasks;
pub mod tints;
pub mod toast;
pub mod tray_menu;
pub mod tray_order;
pub mod usage;
pub mod words;
pub mod zones;

pub use bardeck_shapes::{color, geom, rect, Rect};

/// The one place the product name lives.
pub const APP: &str = "BarDeck";
