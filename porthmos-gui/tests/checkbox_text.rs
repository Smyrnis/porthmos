use std::path::Path;

fn unsized_labels(directory: &Path, found: &mut Vec<String>) {
    for entry in std::fs::read_dir(directory).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            unsized_labels(&path, found);
        } else if path.extension().is_some_and(|extension| extension == "rs") {
            let source = std::fs::read_to_string(&path).unwrap();
            for (index, call) in source.split("checkbox(").enumerate().skip(1) {
                let chain = call.split(';').next().unwrap();
                let chain = chain.split("crate::view::checkbox::style").next().unwrap();
                if chain.contains(".label(") && !call.split(';').next().unwrap().contains(".text_size(13.0)") {
                    found.push(format!("{}: checkbox {index}", path.display()));
                }
            }
        }
    }
}

#[test]
fn every_checkbox_label_uses_the_body_text_size() {
    let mut found = Vec::new();

    unsized_labels(&Path::new(env!("CARGO_MANIFEST_DIR")).join("src"), &mut found);

    assert!(found.is_empty(), "{found:#?}");
}
