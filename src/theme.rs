use ratatui::style::{Color, Modifier, Style};

pub use kennel::text::{age, fit, short_path, wrap};

pub const ACCENT: Color = Color::Magenta;
pub const MUTED: Color = Color::DarkGray;
pub const OK: Color = Color::Green;
pub const WARN: Color = Color::Yellow;
pub const DANGER: Color = Color::Red;

pub fn text() -> Style {
    Style::default()
}

pub fn strong() -> Style {
    Style::default().add_modifier(Modifier::BOLD)
}

pub fn muted() -> Style {
    Style::default().fg(MUTED)
}

pub fn accent() -> Style {
    Style::default().fg(ACCENT).add_modifier(Modifier::BOLD)
}

pub fn danger() -> Style {
    Style::default().fg(DANGER)
}

pub fn warn() -> Style {
    Style::default().fg(WARN)
}

pub fn ok() -> Style {
    Style::default().fg(OK)
}
