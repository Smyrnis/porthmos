use std::path::{Path, PathBuf};

use anyhow::Result;
use iced::{Point, Size, window};
use porthmos_core::persist::{Loaded, read_or_set_aside, toml_problem, write_atomic};
use serde::{Deserialize, Serialize};

const FILE_NAME: &str = "gui-windows.toml";
const SMALLEST_SIDE: f32 = 100.0;
const LARGEST_SIDE: f32 = 16384.0;
const FARTHEST_COORDINATE: f32 = 16384.0;

#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct Placement {
    #[serde(skip_serializing_if = "Option::is_none")]
    width: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    height: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    x: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    y: Option<f32>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    maximized: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct WindowMemory {
    main: Placement,
    #[serde(skip_serializing_if = "Option::is_none")]
    agent_width: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    drawer_height: Option<f32>,
}

pub struct MemoryLoad {
    pub memory: WindowMemory,
    pub warning: Option<String>,
}

pub fn file_in(state_dir: &Path) -> PathBuf {
    state_dir.join(FILE_NAME)
}

fn plausible_side(side: f32) -> bool {
    (SMALLEST_SIDE..=LARGEST_SIDE).contains(&side)
}

fn plausible_coordinate(coordinate: f32) -> bool {
    (-FARTHEST_COORDINATE..=FARTHEST_COORDINATE).contains(&coordinate)
}

impl Placement {
    fn checked(self) -> Placement {
        let size =
            self.width.zip(self.height).filter(|(width, height)| plausible_side(*width) && plausible_side(*height));
        let position = self.x.zip(self.y).filter(|(x, y)| plausible_coordinate(*x) && plausible_coordinate(*y));
        Placement {
            width: size.map(|(width, _)| width),
            height: size.map(|(_, height)| height),
            x: position.map(|(x, _)| x),
            y: position.map(|(_, y)| y),
            maximized: self.maximized,
        }
    }
}

impl WindowMemory {
    fn checked(self) -> WindowMemory {
        WindowMemory {
            main: self.main.checked(),
            agent_width: self.agent_width.filter(|side| plausible_side(*side)),
            drawer_height: self.drawer_height.filter(|side| plausible_side(*side)),
        }
    }

    pub fn load(file: &Path) -> MemoryLoad {
        match read_or_set_aside(file, "window geometry", |text| {
            toml::from_str::<WindowMemory>(text).map_err(|err| toml_problem(text, &err))
        }) {
            Loaded::Missing => MemoryLoad { memory: WindowMemory::default(), warning: None },
            Loaded::Ready(memory) => MemoryLoad { memory: memory.checked(), warning: None },
            Loaded::SetAside { warning, .. } => MemoryLoad { memory: WindowMemory::default(), warning: Some(warning) },
        }
    }

    pub fn save(&self, file: &Path) -> Result<()> {
        write_atomic(file, toml::to_string(self)?.as_bytes(), 0o600)
    }

    pub fn rescaled(&mut self, ratio: f32) {
        self.main.width = self.main.width.map(|width| width * ratio);
        self.main.height = self.main.height.map(|height| height * ratio);
    }

    pub fn resized(&mut self, size: Size) {
        if plausible_side(size.width) && plausible_side(size.height) {
            self.main.width = Some(size.width);
            self.main.height = Some(size.height);
        }
    }

    pub fn panels(&self) -> (Option<f32>, Option<f32>) {
        (self.agent_width, self.drawer_height)
    }

    pub fn set_panels(&mut self, agent_width: Option<f32>, drawer_height: Option<f32>) {
        self.agent_width = agent_width.filter(|side| plausible_side(*side));
        self.drawer_height = drawer_height.filter(|side| plausible_side(*side));
    }

    pub fn maximized(&mut self, maximized: bool) {
        self.main.maximized = maximized;
    }

    pub fn moved(&mut self, position: Point) {
        if plausible_coordinate(position.x) && plausible_coordinate(position.y) {
            self.main.x = Some(position.x);
            self.main.y = Some(position.y);
        }
    }

    pub fn applied_to(&self, mut settings: window::Settings) -> window::Settings {
        let placement = &self.main;
        if let Some((width, height)) = placement.width.zip(placement.height) {
            let floor = settings.min_size.unwrap_or(Size::ZERO);
            settings.size = Size::new(width.max(floor.width), height.max(floor.height));
        }
        if let Some((x, y)) = placement.x.zip(placement.y) {
            settings.position = window::Position::Specific(Point::new(x, y));
        }
        settings.maximized = placement.maximized;
        settings
    }
}

#[cfg(test)]
mod tests;
