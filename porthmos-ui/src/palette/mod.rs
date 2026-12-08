use iced::Color;

pub fn mix(from: Color, to: Color, amount: f32) -> Color {
    Color {
        r: from.r + (to.r - from.r) * amount,
        g: from.g + (to.g - from.g) * amount,
        b: from.b + (to.b - from.b) * amount,
        a: from.a + (to.a - from.a) * amount,
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Palette {
    pub window: Color,
    pub bg: Color,
    pub fg_bright: Color,
    pub fg_focus: Color,
    pub fg: Color,
    pub fg_muted: Color,
    pub fg_dim: Color,
    pub line: Color,
    pub line_strong: Color,
    pub row_focus: Color,
    pub row_focus_inactive: Color,
    pub surface: Color,
    pub accent: Color,
    pub ok: Color,
    pub ok_dim: Color,
    pub err: Color,
    pub idle: Color,
    pub paused: Color,
    pub inactive_file: Color,
    pub inactive_dir: Color,
    pub warn: Color,
    pub raised: Color,
    pub elevated: Color,
    pub terminal: Color,
    pub syntax_keyword: Color,
    pub syntax_string: Color,
    pub syntax_number: Color,
    pub syntax_type: Color,
    pub syntax_function: Color,
    pub server: [Color; 6],
    pub light: bool,
}

impl Palette {
    pub fn iced_theme(&self) -> iced::Theme {
        iced::Theme::custom(
            "Porthmos".to_string(),
            iced::theme::Palette {
                background: self.bg,
                text: self.fg,
                primary: self.accent,
                success: self.ok,
                warning: self.paused,
                danger: self.err,
            },
        )
    }
}
