use std::path::Path;

const CALLS: [&str; 3] = [".spacing(", ".padding(", "Padding::from("];

fn has_a_number(argument: &str) -> bool {
    argument
        .split(|part: char| !(part.is_ascii_alphanumeric() || part == '_' || part == '.'))
        .any(|word| word.parse::<f32>().is_ok_and(|value| value != 0.0))
}

fn literals(directory: &Path, found: &mut Vec<String>) {
    for entry in std::fs::read_dir(directory).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            literals(&path, found);
        } else if path.extension().is_some_and(|extension| extension == "rs") && !path.ends_with("tests.rs") {
            let source = std::fs::read_to_string(&path).unwrap();
            for call in CALLS {
                for rest in source.split(call).skip(1) {
                    let argument = rest.split(')').next().unwrap();
                    if has_a_number(argument) {
                        found.push(format!("{}: {call}{argument})", path.display()));
                    }
                }
            }
        }
    }
}

#[test]
fn spacing_and_padding_are_named() {
    let mut found = Vec::new();
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");

    literals(&source.join("view"), &mut found);
    literals(&source.join("app"), &mut found);

    assert!(found.is_empty(), "use view::spacing or a named const: {found:#?}");
}
