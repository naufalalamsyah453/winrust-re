//! Rendering helpers for the Obsidian bar.
pub use winrust_ui::{gfx, anim};
/// How many text layouts a generation of each renderer's cache holds. A layout costs ~18 KB of private memory whatever its text,
/// and the default (2048 a generation, two generations, made for lists of thousands of rows) let the panels' renderer grow to
/// ~74 MB over a session. A frame of any panel draws and measures under 150 strings; the panels' own renderer, which shows
/// every panel in turn, gets room for a few frames, the others for one.
pub const PANEL_LAYOUTS: usize = 512;
pub const SMALL_LAYOUTS: usize = 128;
pub mod alarm_ring;
pub mod alarms_panel;
pub mod bar;
pub mod cal_popup;
pub mod desk_menu;
pub mod desk_menu_simple;
pub mod file_menu;
pub mod icons;
pub mod island;
pub mod jump;
pub mod lang_popup;
pub mod live;
pub mod load_card;
pub mod menu;
pub mod notice;
pub mod notice_pop;
pub mod panel;
pub mod power_popup;
pub mod remove_popup;
pub mod preview;
pub mod qs_order;
pub mod quick_popup;
pub mod search_panel;
pub mod snip;
pub mod settings_panel;
pub mod start_panel;
pub mod taskview;
pub mod tip;
pub mod toast;
pub mod tray_pick;
pub mod tray_popup;
pub mod winx;
