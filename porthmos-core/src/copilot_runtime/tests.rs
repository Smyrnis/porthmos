use super::*;

const RELEASE_TARGETS: [&str; 5] = [
    "x86_64-unknown-linux-gnu",
    "aarch64-unknown-linux-gnu",
    "x86_64-apple-darwin",
    "aarch64-apple-darwin",
    "x86_64-pc-windows-msvc",
];

#[test]
fn every_release_target_has_a_pin() {
    for target in RELEASE_TARGETS {
        let pin = pin_for(target).unwrap_or_else(|| panic!("no pin for {target}"));
        assert!(pin.url.starts_with("https://github.com/github/copilot-cli/releases/download/v"), "{}", pin.url);
        assert!(pin.url.contains(pin.version) && pin.url.ends_with(".tgz"));
        assert_eq!(pin.sha256.len(), 64);
        assert!(pin.bytes > 100_000_000);
        assert!(pin.members[0].contains("/copilot-runtime"), "{:?}", pin.members);
        assert_eq!(pin.members[0].ends_with(".exe"), target.contains("windows"));
    }
}

#[test]
fn an_unknown_target_has_none() {
    assert!(pin_for("riscv64gc-unknown-linux-gnu").is_none());
}
