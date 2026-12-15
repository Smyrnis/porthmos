pub mod file;

const MID_LUMINANCE: f64 = 0.179;
const READABLE_CONTRAST: f64 = 4.5;
pub const ACCENT_CHOICES: [Rgb; 6] = [
    Rgb(0x3d, 0x8b, 0xff),
    Rgb(0x14, 0xa3, 0xa3),
    Rgb(0x2f, 0xa3, 0x6b),
    Rgb(0xe0, 0x8a, 0x1e),
    Rgb(0xe5, 0x48, 0x4d),
    Rgb(0x8a, 0x8f, 0x98),
];
const CUBE_STEPS: [u8; 6] = [0, 95, 135, 175, 215, 255];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rgb(pub u8, pub u8, pub u8);

impl Rgb {
    pub fn parse(text: &str) -> Option<Rgb> {
        let digits = text.strip_prefix('#')?;
        if digits.len() != 6 || !digits.chars().all(|c| c.is_ascii_hexdigit()) {
            return None;
        }
        let channel = |range: std::ops::Range<usize>| u8::from_str_radix(&digits[range], 16).ok();
        Some(Rgb(channel(0..2)?, channel(2..4)?, channel(4..6)?))
    }

    fn luminance(self) -> f64 {
        let linear = |channel: u8| {
            let value = f64::from(channel) / 255.0;
            if value <= 0.03928 { value / 12.92 } else { ((value + 0.055) / 1.055).powf(2.4) }
        };
        0.2126 * linear(self.0) + 0.7152 * linear(self.1) + 0.0722 * linear(self.2)
    }

    pub fn contrast(self, other: Rgb) -> f64 {
        let (first, second) = (self.luminance(), other.luminance());
        let (lighter, darker) = if first >= second { (first, second) } else { (second, first) };
        (lighter + 0.05) / (darker + 0.05)
    }

    pub fn hex(self) -> String {
        format!("#{:02x}{:02x}{:02x}", self.0, self.1, self.2)
    }

    fn readable_on(self, background: Rgb) -> Rgb {
        let toward: u16 = if background.luminance() > MID_LUMINANCE { 0 } else { 255 };
        let step = |channel: u8| ((u16::from(channel) * 9 + toward) / 10) as u8;
        let mut color = self;
        for _ in 0..20 {
            if color.contrast(background) >= READABLE_CONTRAST {
                break;
            }
            color = Rgb(step(color.0), step(color.1), step(color.2));
        }
        color
    }

    pub fn nearest_indexed(self) -> u8 {
        let Rgb(red, green, blue) = self;
        let level = |value: u8| -> u8 {
            (0..6u8).min_by_key(|i| (i32::from(CUBE_STEPS[usize::from(*i)]) - i32::from(value)).abs()).unwrap_or(0)
        };
        let cube = |r: u8, g: u8, b: u8| 16 + 36 * r + 6 * g + b;
        let cube_index = cube(level(red), level(green), level(blue));
        let cube_rgb = |index: u8| {
            let offset = index - 16;
            let step = |position: u8| i32::from(CUBE_STEPS[usize::from(position)]);
            (step(offset / 36), step(offset / 6 % 6), step(offset % 6))
        };
        let distance = |(r, g, b): (i32, i32, i32)| {
            (r - i32::from(red)).pow(2) + (g - i32::from(green)).pow(2) + (b - i32::from(blue)).pow(2)
        };

        let average = (i32::from(red) + i32::from(green) + i32::from(blue)) / 3;
        let grey_step = ((average - 8 + 5) / 10).clamp(0, 23) as u8;
        let grey_value = 8 + 10 * i32::from(grey_step);
        let grey_index = 232 + grey_step;

        if distance((grey_value, grey_value, grey_value)) < distance(cube_rgb(cube_index)) {
            grey_index
        } else {
            cube_index
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ColorScheme {
    pub window: Rgb,
    pub bg: Rgb,
    pub fg_bright: Rgb,
    pub fg_focus: Rgb,
    pub fg: Rgb,
    pub fg_muted: Rgb,
    pub fg_dim: Rgb,
    pub line: Rgb,
    pub line_strong: Rgb,
    pub row_focus: Rgb,
    pub row_focus_inactive: Rgb,
    pub surface: Rgb,
    pub accent: Rgb,
    pub ok: Rgb,
    pub ok_dim: Rgb,
    pub err: Rgb,
    pub idle: Rgb,
    pub paused: Rgb,
    pub inactive_file: Rgb,
    pub inactive_dir: Rgb,
    pub warn: Rgb,
    pub info: Rgb,
    pub raised: Rgb,
    pub elevated: Rgb,
    pub terminal: Rgb,
    pub syntax_keyword: Rgb,
    pub syntax_string: Rgb,
    pub syntax_number: Rgb,
    pub syntax_type: Rgb,
    pub syntax_function: Rgb,
    pub server: [Rgb; 6],
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum ThemeBase {
    #[default]
    System,
    Dark,
    HighContrast,
    Light,
}

impl ThemeBase {
    pub const NAMES: [&'static str; 4] = ["dark", "high-contrast", "light", "system"];

    pub fn parse(name: &str) -> Option<Self> {
        match name {
            "dark" => Some(Self::Dark),
            "high-contrast" => Some(Self::HighContrast),
            "light" => Some(Self::Light),
            "system" => Some(Self::System),
            _ => None,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Dark => Self::NAMES[0],
            Self::HighContrast => Self::NAMES[1],
            Self::Light => Self::NAMES[2],
            Self::System => Self::NAMES[3],
        }
    }

    pub fn scheme(self) -> ColorScheme {
        self.scheme_for(false)
    }

    pub fn scheme_for(self, system_light: bool) -> ColorScheme {
        match self {
            Self::System if system_light => ColorScheme::light(),
            Self::System | Self::Dark => ColorScheme::dark(),
            Self::HighContrast => ColorScheme::high_contrast(),
            Self::Light => ColorScheme::light(),
        }
    }
}

impl Default for ColorScheme {
    fn default() -> Self {
        Self::dark()
    }
}

impl ColorScheme {
    pub const fn dark() -> Self {
        Self {
            window: Rgb(0x16, 0x17, 0x1a),
            bg: Rgb(0x11, 0x12, 0x14),
            fg_bright: Rgb(0xf5, 0xf5, 0xf7),
            fg_focus: Rgb(0xff, 0xff, 0xff),
            fg: Rgb(0xe3, 0xe4, 0xe8),
            fg_muted: Rgb(0xa5, 0xa7, 0xaf),
            fg_dim: Rgb(0x92, 0x94, 0x9c),
            line: Rgb(0x25, 0x26, 0x2b),
            line_strong: Rgb(0x36, 0x37, 0x3d),
            row_focus: Rgb(0x1d, 0x2c, 0x45),
            row_focus_inactive: Rgb(0x26, 0x28, 0x2d),
            surface: Rgb(0x1d, 0x1e, 0x22),
            accent: Rgb(0x4a, 0x93, 0xff),
            ok: Rgb(0x3f, 0xb6, 0x7a),
            ok_dim: Rgb(0x3a, 0xa5, 0x6f),
            err: Rgb(0xf0, 0x67, 0x5f),
            idle: Rgb(0x4c, 0x4c, 0x54),
            paused: Rgb(0x9a, 0x9a, 0xa3),
            inactive_file: Rgb(0xa4, 0xa4, 0xac),
            inactive_dir: Rgb(0xbc, 0xbc, 0xc4),
            warn: Rgb(0xe0, 0xa3, 0x3a),
            info: Rgb(0x56, 0xbf, 0xdc),
            raised: Rgb(0x26, 0x27, 0x2c),
            elevated: Rgb(0x28, 0x29, 0x2e),
            terminal: Rgb(0x0c, 0x0d, 0x0e),
            syntax_keyword: Rgb(0xc4, 0xa3, 0xdd),
            syntax_string: Rgb(0xa5, 0xc5, 0x8a),
            syntax_number: Rgb(0xd9, 0xa0, 0x7c),
            syntax_type: Rgb(0x7f, 0xc4, 0xc4),
            syntax_function: Rgb(0x8f, 0xb4, 0xe8),
            server: [
                Rgb(0xe8, 0x8a, 0xc4),
                Rgb(0xf2, 0x9b, 0x54),
                Rgb(0xe6, 0xcc, 0x5c),
                Rgb(0x63, 0xc9, 0x86),
                Rgb(0x66, 0xa8, 0xf2),
                Rgb(0xb8, 0x8c, 0xf0),
            ],
        }
    }

    pub const fn high_contrast() -> Self {
        Self {
            window: Rgb(0x00, 0x00, 0x00),
            bg: Rgb(0x00, 0x00, 0x00),
            fg_bright: Rgb(0xf5, 0xf5, 0xf5),
            fg_focus: Rgb(0xff, 0xff, 0xff),
            fg: Rgb(0xe6, 0xe6, 0xe6),
            fg_muted: Rgb(0xd2, 0xd2, 0xd2),
            fg_dim: Rgb(0xc4, 0xc4, 0xc4),
            line: Rgb(0x70, 0x70, 0x70),
            line_strong: Rgb(0xb8, 0xb8, 0xb8),
            row_focus: Rgb(0x1c, 0x33, 0x54),
            row_focus_inactive: Rgb(0x18, 0x28, 0x3d),
            surface: Rgb(0x10, 0x10, 0x10),
            accent: Rgb(0xff, 0xd4, 0x00),
            ok: Rgb(0x86, 0xe5, 0x8a),
            ok_dim: Rgb(0x7a, 0xd8, 0x7e),
            err: Rgb(0xff, 0xb0, 0xb0),
            idle: Rgb(0x76, 0x76, 0x76),
            paused: Rgb(0xc8, 0xc8, 0xc8),
            inactive_file: Rgb(0xc8, 0xc8, 0xc8),
            inactive_dir: Rgb(0xd8, 0xd8, 0xd8),
            warn: Rgb(0xff, 0xd8, 0x66),
            info: Rgb(0x7d, 0xdc, 0xff),
            raised: Rgb(0x1c, 0x1c, 0x1c),
            elevated: Rgb(0x18, 0x18, 0x18),
            terminal: Rgb(0x00, 0x00, 0x00),
            syntax_keyword: Rgb(0xe0, 0xba, 0xff),
            syntax_string: Rgb(0xb8, 0xe8, 0x9a),
            syntax_number: Rgb(0xff, 0xb9, 0x8a),
            syntax_type: Rgb(0x8e, 0xf0, 0xf0),
            syntax_function: Rgb(0xa8, 0xcc, 0xff),
            server: [
                Rgb(0xff, 0xa8, 0xde),
                Rgb(0xff, 0xb3, 0x6b),
                Rgb(0xff, 0xea, 0x70),
                Rgb(0x7d, 0xf2, 0xa0),
                Rgb(0x8c, 0xc4, 0xff),
                Rgb(0xd4, 0xb0, 0xff),
            ],
        }
    }

    pub const fn light() -> Self {
        Self {
            window: Rgb(0xf6, 0xf6, 0xf7),
            bg: Rgb(0xff, 0xff, 0xff),
            fg_bright: Rgb(0x0f, 0x10, 0x12),
            fg_focus: Rgb(0x00, 0x00, 0x00),
            fg: Rgb(0x1f, 0x20, 0x24),
            fg_muted: Rgb(0x5c, 0x5f, 0x67),
            fg_dim: Rgb(0x65, 0x68, 0x70),
            line: Rgb(0xe7, 0xe7, 0xea),
            line_strong: Rgb(0xd3, 0xd4, 0xd8),
            row_focus: Rgb(0xe1, 0xec, 0xfb),
            row_focus_inactive: Rgb(0xec, 0xec, 0xef),
            surface: Rgb(0xff, 0xff, 0xff),
            accent: Rgb(0x0a, 0x62, 0xd9),
            ok: Rgb(0x14, 0x79, 0x49),
            ok_dim: Rgb(0x14, 0x79, 0x49),
            err: Rgb(0xc4, 0x31, 0x2a),
            idle: Rgb(0xae, 0xae, 0xb6),
            paused: Rgb(0x52, 0x52, 0x5a),
            inactive_file: Rgb(0x4e, 0x4e, 0x56),
            inactive_dir: Rgb(0x36, 0x36, 0x3d),
            warn: Rgb(0x94, 0x5e, 0x00),
            info: Rgb(0x0a, 0x6a, 0x88),
            raised: Rgb(0xef, 0xef, 0xf1),
            elevated: Rgb(0xff, 0xff, 0xff),
            terminal: Rgb(0xfb, 0xfb, 0xfc),
            syntax_keyword: Rgb(0x6a, 0x2a, 0x8a),
            syntax_string: Rgb(0x2e, 0x5a, 0x14),
            syntax_number: Rgb(0x8a, 0x3a, 0x0a),
            syntax_type: Rgb(0x0e, 0x5a, 0x6a),
            syntax_function: Rgb(0x1a, 0x3f, 0x8a),
            server: [
                Rgb(0xa8, 0x24, 0x74),
                Rgb(0x9c, 0x4c, 0x05),
                Rgb(0x77, 0x5d, 0x00),
                Rgb(0x1b, 0x6e, 0x3b),
                Rgb(0x1c, 0x59, 0xa6),
                Rgb(0x6b, 0x3d, 0xab),
            ],
        }
    }

    pub const ROLES: [&'static str; 30] = [
        "window",
        "bg",
        "fg_bright",
        "fg_focus",
        "fg",
        "fg_muted",
        "fg_dim",
        "line",
        "line_strong",
        "row_focus",
        "row_focus_inactive",
        "surface",
        "accent",
        "ok",
        "ok_dim",
        "err",
        "idle",
        "paused",
        "inactive_file",
        "inactive_dir",
        "warn",
        "info",
        "syntax_keyword",
        "syntax_string",
        "syntax_number",
        "syntax_type",
        "syntax_function",
        "raised",
        "elevated",
        "terminal",
    ];

    pub fn role_mut(&mut self, name: &str) -> Option<&mut Rgb> {
        Some(match name {
            "window" => &mut self.window,
            "bg" => &mut self.bg,
            "fg_bright" => &mut self.fg_bright,
            "fg_focus" => &mut self.fg_focus,
            "fg" => &mut self.fg,
            "fg_muted" => &mut self.fg_muted,
            "fg_dim" => &mut self.fg_dim,
            "line" => &mut self.line,
            "line_strong" => &mut self.line_strong,
            "row_focus" => &mut self.row_focus,
            "row_focus_inactive" => &mut self.row_focus_inactive,
            "surface" => &mut self.surface,
            "accent" => &mut self.accent,
            "ok" => &mut self.ok,
            "ok_dim" => &mut self.ok_dim,
            "err" => &mut self.err,
            "idle" => &mut self.idle,
            "paused" => &mut self.paused,
            "inactive_file" => &mut self.inactive_file,
            "inactive_dir" => &mut self.inactive_dir,
            "warn" => &mut self.warn,
            "info" => &mut self.info,
            "syntax_keyword" => &mut self.syntax_keyword,
            "syntax_string" => &mut self.syntax_string,
            "syntax_number" => &mut self.syntax_number,
            "syntax_type" => &mut self.syntax_type,
            "syntax_function" => &mut self.syntax_function,
            "raised" => &mut self.raised,
            "elevated" => &mut self.elevated,
            "terminal" => &mut self.terminal,
            _ => return None,
        })
    }

    pub fn is_light(&self) -> bool {
        self.bg.luminance() > MID_LUMINANCE
    }

    pub fn with_accent(self, accent: Option<Rgb>) -> Self {
        let accent =
            accent.map(|color| if ACCENT_CHOICES.contains(&color) { color.readable_on(self.bg) } else { color });
        Self { accent: accent.unwrap_or(self.accent), ..self }
    }
}

#[cfg(test)]
mod tests;
