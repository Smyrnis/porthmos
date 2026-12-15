fn rust_sources(dir: &std::path::Path, found: &mut Vec<std::path::PathBuf>) {
    for entry in std::fs::read_dir(dir).unwrap().flatten() {
        let path = entry.path();
        if path.is_dir() {
            rust_sources(&path, found);
            continue;
        }
        let name = path.file_name().unwrap().to_string_lossy().into_owned();
        if name.ends_with(".rs") && name != "tests.rs" && name != "testing.rs" {
            found.push(path);
        }
    }
}

fn squeezed(path: &std::path::Path) -> String {
    std::fs::read_to_string(path).unwrap().chars().filter(|c| !c.is_whitespace()).collect()
}

#[test]
fn the_old_notice_helper_is_gone() {
    let mut files = Vec::new();
    rust_sources(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src"), &mut files);

    let mut offenders = Vec::new();
    for path in files {
        let text = squeezed(&path);
        if text.contains(".notice(") {
            offenders.push(path.display().to_string());
        }
    }

    assert!(offenders.is_empty(), "these files still use the old notice helper: {offenders:?}");
}

#[test]
fn notice_events_are_only_built_in_the_reporter_and_the_info_helper() {
    let mut files = Vec::new();
    rust_sources(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src"), &mut files);

    let source = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut counts = Vec::new();
    for path in files {
        let text = squeezed(&path);
        let built = text.matches("Event::Notice{").count() + text.matches("useEvent::Notice").count();
        if built > 0 {
            counts.push((path.strip_prefix(&source).unwrap().display().to_string().replace('\\', "/"), built));
        }
    }
    counts.sort();

    assert_eq!(counts, vec![("engine/event.rs".to_string(), 1), ("engine/mod.rs".to_string(), 1)], "{counts:?}");
}
