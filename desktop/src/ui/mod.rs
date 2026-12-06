// The design system (colors, themes, the style numbers, motion and the shared
// controls) lands before the views built on it, so parts of it go unused
// until they are: the allows below go once every view is on it.

mod account_menu;
mod account_setting;
mod accounts;
mod answer;
pub mod api_model;
mod app_mark;
mod attend;
pub mod badge;
mod brake;
mod branches;
mod callers;
mod cards;
mod changes;
mod chrome;
#[allow(dead_code)]
mod color;
mod commands;
mod composer;
mod confirm;
#[allow(dead_code)]
pub mod controls;
mod copies;
#[cfg(debug_assertions)]
pub mod demo;
pub mod dock_menu;
mod editor_setting;
mod elsewhere;
mod filters;
#[cfg(test)]
mod focus_tests;
mod footprint;
mod forms;
#[allow(dead_code)]
mod fx;
mod glance;
mod hand_off;
#[cfg(test)]
mod headless;
mod help;
#[cfg(test)]
mod ime_tests;
mod inbox;
mod key_changer;
mod keyboard;
mod library;
pub mod locked;
mod logos;
mod marks;
mod menu;
mod meter;
pub mod mini;
pub mod motion;
mod new_tab;
mod notes;
mod onboarding;
mod overlay;
#[allow(dead_code)]
mod palettes;
mod pane;
mod panes;
mod pick_up;
mod picker;
mod pins;
mod ports;
mod program_copy;
mod program_resume;
mod prompts;
pub mod quicklook;
mod race;
mod receipt;
mod receipts;
mod resume;
mod runaway;
mod screens;
pub mod scroll;
mod selection;
mod sets;
mod settings;
mod sidebar;
mod snooze;
mod spring;
#[allow(dead_code)]
pub mod style;
#[allow(dead_code)]
mod swatch;
mod switcher;
mod tab_row;
mod tabs;
mod task;
#[allow(dead_code)]
pub mod theme;
mod tight;
mod timeline;
mod toasts;
pub mod tray_model;
mod tripwire;
mod turns;
mod undo_setting;
mod usage;
mod wake_look;
mod watch;
mod when_quits;
mod who_commits;
mod who_wrote;
pub mod workspace;
mod workspaces;
