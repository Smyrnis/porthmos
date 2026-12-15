//! The Copilot runtime Porthmos downloads on request. The version matches the `copilot-sdk` crate.

use porthmos_update::Pinned;

const VERSION: &str = "1.0.125";

pub const COPILOT_LICENSE_URL: &str = "https://github.com/github/copilot-cli/blob/main/LICENSE.md";

fn pin(
    url: &'static str, sha256: &'static str, bytes: u64, members: &'static [&'static str],
) -> Option<Pinned<'static>> {
    Some(Pinned { version: VERSION, url, sha256, bytes, members })
}

pub fn pin_for(target: &str) -> Option<Pinned<'static>> {
    match target {
        "x86_64-unknown-linux-gnu" => pin(
            "https://github.com/github/copilot-cli/releases/download/v1.0.125/github-copilot-1.0.125-linux-x64.tgz",
            "c8a0933641e456b8521c001c859d0efc5f8f93965585d20c2b5d2cc96407610e",
            140_187_189,
            &["package/prebuilds/linux-x64/copilot-runtime", "package/prebuilds/linux-x64/runtime.node"],
        ),
        "aarch64-unknown-linux-gnu" => pin(
            "https://github.com/github/copilot-cli/releases/download/v1.0.125/github-copilot-1.0.125-linux-arm64.tgz",
            "a543a6ec575b00f38cdf3c5a0e587ca1167a3982f7cb405e52fff36a389a81f5",
            134_481_399,
            &["package/prebuilds/linux-arm64/copilot-runtime", "package/prebuilds/linux-arm64/runtime.node"],
        ),
        "x86_64-apple-darwin" => pin(
            "https://github.com/github/copilot-cli/releases/download/v1.0.125/github-copilot-1.0.125-darwin-x64.tgz",
            "ce498e5c9df3ebaf94812e5f254f325fdb8b232985839204530860f5aaee25df",
            135_348_997,
            &["package/prebuilds/darwin-x64/copilot-runtime", "package/prebuilds/darwin-x64/runtime.node"],
        ),
        "aarch64-apple-darwin" => pin(
            "https://github.com/github/copilot-cli/releases/download/v1.0.125/github-copilot-1.0.125-darwin-arm64.tgz",
            "9e747d16fe72dcb5871bee1d0203316606fb1c845b4a6363af7b531332bdaa33",
            129_928_367,
            &["package/prebuilds/darwin-arm64/copilot-runtime", "package/prebuilds/darwin-arm64/runtime.node"],
        ),
        "x86_64-pc-windows-msvc" => pin(
            "https://github.com/github/copilot-cli/releases/download/v1.0.125/github-copilot-1.0.125-win32-x64.tgz",
            "b402a46b3ba2676e4584bbde87de77ba5c77d9d4db6bca5ea11008a2f53ffb12",
            118_238_990,
            &["package/prebuilds/win32-x64/copilot-runtime.exe", "package/prebuilds/win32-x64/runtime.node"],
        ),
        _ => None,
    }
}

#[cfg(test)]
mod tests;
