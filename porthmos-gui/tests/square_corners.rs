use std::path::Path;

fn rounded(directory: &Path, found: &mut Vec<String>) {
    for entry in std::fs::read_dir(directory).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            rounded(&path, found);
        } else if path.extension().is_some_and(|extension| extension == "rs") && !path.ends_with("tests.rs") {
            let source = std::fs::read_to_string(&path).unwrap();
            for rest in source.split("radius: ").skip(1) {
                if !(rest.starts_with("radius::") || rest.starts_with("0.0.into()")) {
                    found.push(format!("{}: radius: {}", path.display(), rest.lines().next().unwrap()));
                }
            }
        }
    }
}

#[test]
fn every_corner_comes_from_the_radius_constants() {
    let mut found = Vec::new();

    rounded(&Path::new(env!("CARGO_MANIFEST_DIR")).join("src"), &mut found);

    assert!(found.is_empty(), "use view::radius: {found:#?}");
}
