//! The Spookery palette: its colors, the title bar's gradient, and how the window paints them.

use ratatui::style::{self, Style};
use ratatui::text::Span;
use ratatui::widgets::{Block, BorderType};

/// One color of the palette: its truecolor value and its 256-color fallback.
#[derive(Clone, Copy)]
pub(super) struct Color {
    rgb: u32,
    ansi_index: u8,
}

impl Color {
    const fn new(rgb: u32, ansi_index: u8) -> Self {
        Self { rgb, ansi_index }
    }
}

pub(super) const VOID: Color = Color::new(0x000000, 16);
pub(super) const GOLD: Color = Color::new(0xffca51, 221);
pub(super) const AMBER: Color = Color::new(0xffb43d, 215);
pub(super) const ORANGE: Color = Color::new(0xff9d35, 208);
pub(super) const TANGERINE: Color = Color::new(0xf98835, 209);
pub(super) const EMBER: Color = Color::new(0xf27539, 202);
pub(super) const FLAME: Color = Color::new(0xe76648, 203);
pub(super) const SCARLET: Color = Color::new(0xd85b5b, 167);
pub(super) const ROSE: Color = Color::new(0xce4f6d, 168);
pub(super) const BERRY: Color = Color::new(0xca3a7d, 162);
pub(super) const PLUM: Color = Color::new(0xb7308b, 163);
pub(super) const MULBERRY: Color = Color::new(0xa21d85, 126);
pub(super) const PARCHMENT: Color = Color::new(0xd9c79f, 187);
pub(super) const ASH: Color = Color::new(0x8c8270, 101);
pub(super) const DUSK: Color = Color::new(0x1e0f21, 234);

/// The title bar's letters, one gradient band each, gold to plum.
pub(super) const TITLE_LETTERS: [(char, Color); 8] = [
    ('S', GOLD),
    ('P', AMBER),
    ('O', ORANGE),
    ('O', TANGERINE),
    ('K', FLAME),
    ('E', SCARLET),
    ('R', BERRY),
    ('Y', PLUM),
];

/// How the window paints a palette color: as its truecolor value, or as its 256-color fallback.
#[derive(Clone, Copy)]
pub(super) struct Palette {
    pub(super) is_truecolor: bool,
}

impl Palette {
    pub(super) fn color(self, color: Color) -> style::Color {
        if self.is_truecolor {
            let [_, r, g, b] = color.rgb.to_be_bytes();
            style::Color::Rgb(r, g, b)
        } else {
            style::Color::Indexed(color.ansi_index)
        }
    }

    pub(super) fn style(self, color: Color) -> Style {
        Style::new().fg(self.color(color))
    }

    pub(super) fn span(self, content: impl Into<String>, color: Color) -> Span<'static> {
        Span::styled(content.into(), self.style(color))
    }

    /// A rounded border with `title` on it: plum with an amber title when `is_highlighted`, else
    /// mulberry with a tangerine title.
    pub(super) fn build_titled_border(self, title: &str, is_highlighted: bool) -> Block<'static> {
        let (border_color, title_color) = if is_highlighted {
            (PLUM, AMBER)
        } else {
            (MULBERRY, TANGERINE)
        };
        Block::bordered()
            .border_type(BorderType::Rounded)
            .border_style(self.style(border_color))
            .title(self.span(format!(" {title} "), title_color))
    }
}
