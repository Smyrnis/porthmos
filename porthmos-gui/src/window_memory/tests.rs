use iced::{Point, Size, window};

use super::*;

fn defaults() -> window::Settings {
    window::Settings { size: Size::new(1100.0, 700.0), ..window::Settings::default() }
}

fn specific(settings: &window::Settings) -> Option<Point> {
    match settings.position {
        window::Position::Specific(point) => Some(point),
        _ => None,
    }
}

#[test]
fn nothing_remembered_leaves_the_settings_alone() {
    let memory = WindowMemory::default();

    let settings = memory.applied_to(defaults());

    assert_eq!(settings.size, Size::new(1100.0, 700.0));
    assert!(matches!(settings.position, window::Position::Default));
}

#[test]
fn a_remembered_size_and_position_replace_the_defaults() {
    let mut memory = WindowMemory::default();
    memory.resized(Size::new(900.0, 640.0));
    memory.moved(Point::new(120.0, 80.0));

    let settings = memory.applied_to(defaults());

    assert_eq!(settings.size, Size::new(900.0, 640.0));
    assert_eq!(specific(&settings), Some(Point::new(120.0, 80.0)));
}

#[test]
fn a_size_without_a_position_keeps_the_default_position() {
    let mut memory = WindowMemory::default();
    memory.resized(Size::new(800.0, 500.0));

    let settings = memory.applied_to(defaults());

    assert_eq!(settings.size, Size::new(800.0, 500.0));
    assert!(matches!(settings.position, window::Position::Default));
}

#[test]
fn a_position_without_a_size_keeps_the_default_size() {
    let mut memory = WindowMemory::default();
    memory.moved(Point::new(40.0, 60.0));

    let settings = memory.applied_to(defaults());

    assert_eq!(settings.size, Size::new(1100.0, 700.0));
    assert_eq!(specific(&settings), Some(Point::new(40.0, 60.0)));
}

#[test]
fn a_minimized_window_does_not_overwrite_what_was_remembered() {
    let mut memory = WindowMemory::default();
    memory.resized(Size::new(900.0, 600.0));
    memory.moved(Point::new(10.0, 20.0));

    memory.resized(Size::new(0.0, 0.0));
    memory.moved(Point::new(-32000.0, -32000.0));

    let settings = memory.applied_to(defaults());
    assert_eq!(settings.size, Size::new(900.0, 600.0));
    assert_eq!(specific(&settings), Some(Point::new(10.0, 20.0)));
}

#[test]
fn sizes_and_positions_that_are_not_plausible_are_never_recorded() {
    let mut memory = WindowMemory::default();
    for size in [
        Size::new(f32::NAN, 600.0),
        Size::new(900.0, f32::INFINITY),
        Size::new(99.0, 600.0),
        Size::new(900.0, 99.0),
        Size::new(20000.0, 600.0),
        Size::new(900.0, 20000.0),
    ] {
        memory.resized(size);
    }
    for point in [
        Point::new(f32::NAN, 0.0),
        Point::new(0.0, f32::NEG_INFINITY),
        Point::new(-20000.0, 0.0),
        Point::new(0.0, 20000.0),
    ] {
        memory.moved(point);
    }

    assert_eq!(memory, WindowMemory::default());
}

#[test]
fn the_edge_values_of_the_plausible_range_are_accepted() {
    let mut memory = WindowMemory::default();
    memory.resized(Size::new(100.0, 16384.0));
    memory.moved(Point::new(-16384.0, 16384.0));

    let settings = memory.applied_to(defaults());

    assert_eq!(settings.size, Size::new(100.0, 16384.0));
    assert_eq!(specific(&settings), Some(Point::new(-16384.0, 16384.0)));
}

#[test]
fn a_remembered_position_may_be_negative_for_a_monitor_left_of_the_first() {
    let mut memory = WindowMemory::default();
    memory.moved(Point::new(-1800.0, 40.0));

    assert_eq!(specific(&memory.applied_to(defaults())), Some(Point::new(-1800.0, 40.0)));
}

#[test]
fn a_remembered_size_never_goes_below_the_windows_own_minimum() {
    let mut memory = WindowMemory::default();
    memory.resized(Size::new(200.0, 150.0));
    let base = window::Settings { min_size: Some(Size::new(480.0, 320.0)), ..defaults() };

    let settings = memory.applied_to(base);

    assert_eq!(settings.size, Size::new(480.0, 320.0));
}

#[test]
fn saving_then_loading_gives_back_the_same_memory() {
    let dir = tempfile::tempdir().unwrap();
    let mut memory = WindowMemory::default();
    memory.resized(Size::new(900.5, 640.0));
    memory.moved(Point::new(-120.0, 80.0));

    memory.save(&file_in(dir.path())).unwrap();
    let loaded = WindowMemory::load(&file_in(dir.path()));

    assert_eq!(loaded.memory, memory);
    assert_eq!(loaded.warning, None);
}

#[test]
fn loading_a_missing_file_gives_an_empty_memory_without_a_warning() {
    let dir = tempfile::tempdir().unwrap();

    let loaded = WindowMemory::load(&file_in(dir.path()));

    assert_eq!(loaded.memory, WindowMemory::default());
    assert_eq!(loaded.warning, None);
}

#[test]
fn a_broken_file_is_set_aside_with_a_warning_and_gives_an_empty_memory() {
    let dir = tempfile::tempdir().unwrap();
    let file = file_in(dir.path());
    std::fs::write(&file, "main = [ not toml").unwrap();

    let loaded = WindowMemory::load(&file);

    assert_eq!(loaded.memory, WindowMemory::default());
    assert!(loaded.warning.is_some());
    assert!(!file.exists());
    assert!(dir.path().join("gui-windows.toml.broken").exists());
}

#[test]
fn values_that_are_not_plausible_in_the_file_are_dropped_on_load() {
    let dir = tempfile::tempdir().unwrap();
    let file = file_in(dir.path());
    std::fs::write(&file, "[main]\nwidth = 0.0\nheight = 0.0\nx = -32000.0\ny = -32000.0\n").unwrap();

    let loaded = WindowMemory::load(&file);

    assert_eq!(loaded.memory.applied_to(defaults()).size, Size::new(1100.0, 700.0));
    assert!(matches!(loaded.memory.applied_to(defaults()).position, window::Position::Default));
}

#[test]
fn unknown_fields_in_the_file_do_not_break_loading() {
    let dir = tempfile::tempdir().unwrap();
    let file = file_in(dir.path());
    std::fs::write(&file, "future = 1\n\n[main]\nwidth = 900.0\nheight = 600.0\nmaximized = true\n").unwrap();

    let loaded = WindowMemory::load(&file);

    assert_eq!(loaded.warning, None);
    assert_eq!(loaded.memory.applied_to(defaults()).size, Size::new(900.0, 600.0));
}

#[test]
fn the_file_lives_in_the_state_directory_under_its_own_name() {
    assert_eq!(file_in(std::path::Path::new("/state")), std::path::PathBuf::from("/state/gui-windows.toml"));
}

#[cfg(unix)]
#[test]
fn the_saved_file_is_private_to_the_user() {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir().unwrap();
    let file = file_in(dir.path());

    WindowMemory::default().save(&file).unwrap();

    assert_eq!(std::fs::metadata(&file).unwrap().permissions().mode() & 0o777, 0o600);
}

#[test]
fn a_maximized_window_is_remembered_beside_its_normal_size() {
    let mut memory = WindowMemory::default();
    memory.resized(Size::new(900.0, 640.0));
    memory.maximized(true);

    let settings = memory.applied_to(defaults());

    assert!(settings.maximized);
    assert_eq!(settings.size, Size::new(900.0, 640.0));
}

#[test]
fn nothing_remembered_does_not_maximize() {
    let settings = WindowMemory::default().applied_to(defaults());

    assert!(!settings.maximized);
}

#[test]
fn the_maximized_state_survives_saving_and_loading() {
    let dir = tempfile::tempdir().unwrap();
    let mut memory = WindowMemory::default();
    memory.maximized(true);

    memory.save(&file_in(dir.path())).unwrap();
    let loaded = WindowMemory::load(&file_in(dir.path()));

    assert_eq!(loaded.memory, memory);
    assert!(loaded.memory.applied_to(defaults()).maximized);
}

#[test]
fn a_file_without_the_maximized_key_loads_as_not_maximized() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(file_in(dir.path()), "[main]\nwidth = 900.0\nheight = 640.0\n").unwrap();

    let loaded = WindowMemory::load(&file_in(dir.path()));

    assert!(!loaded.memory.applied_to(defaults()).maximized);
}

#[test]
fn an_old_window_memory_with_other_windows_still_loads() {
    let folder = tempfile::tempdir().unwrap();
    let file = file_in(folder.path());
    let old = ["main", "settings", "connections", "search"]
        .map(|window| format!("[{window}]\nwidth = 900.0\nheight = 600.0\nx = 10.0\ny = 20.0\n"))
        .join("\n");
    std::fs::write(&file, old).unwrap();

    let loaded = WindowMemory::load(&file);

    assert!(loaded.warning.is_none());
    let settings = loaded.memory.applied_to(defaults());
    assert_eq!(settings.size, Size::new(900.0, 600.0));
    assert_eq!(specific(&settings), Some(Point::new(10.0, 20.0)));
    assert!(file.exists());
}

#[test]
fn a_new_text_size_keeps_the_window_the_same_size_on_screen() {
    let mut memory = WindowMemory::default();
    memory.resized(iced::Size::new(1300.0, 650.0));

    memory.rescaled(13.0 / 15.0);

    let applied = memory.applied_to(iced::window::Settings::default());
    assert!((applied.size.width * 15.0 / 13.0 - 1300.0).abs() < 0.01);
    assert!((applied.size.height * 15.0 / 13.0 - 650.0).abs() < 0.01);
}

#[test]
fn the_panel_sizes_are_saved_read_back_and_nonsense_is_dropped() {
    let mut memory = WindowMemory::default();
    memory.set_panels(Some(420.0), Some(f32::NAN));
    assert_eq!(memory.panels(), (Some(420.0), None));
    let text = toml::to_string(&memory).unwrap();
    let back: WindowMemory = toml::from_str(&text).unwrap();
    assert_eq!(back.panels(), (Some(420.0), None));
    let bad: WindowMemory = toml::from_str("agent_width = 3.0\ndrawer_height = 200.0\n").unwrap();
    assert_eq!(bad.checked().panels(), (None, Some(200.0)));
}
