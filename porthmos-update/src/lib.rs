mod check;
mod digest;
mod fetch;
mod install;
mod manifest;
mod pinned;
mod product;
mod signature;
mod stage;
mod staged;
mod target;
#[cfg(test)]
mod testing;
mod unpack;

pub mod keys;

pub use check::{CheckError, Checker, Outcome, UpdateInfo};
pub use digest::{sha256_hex, sha256_hex_of_file};
pub use install::{InstallError, InstallPlace, Installed, forget_previous_version, install, install_place};
pub use manifest::{Artifact, Manifest};
pub use pinned::{
    Pinned, PinnedError, install as install_pinned, installed as pinned_program, remove as remove_pinned,
};
pub use product::{Channel, Product, feed_release, manifest_url_for};
pub use semver::Version;
pub use signature::{KeyPair, PublicKey, VerifyError, generate_key_pair, parse_public_key, sign, verify};
pub use stage::{StageError, Stager};
pub use staged::{Staged, UpdateDir, discard_staged, find_staged, record_staged, remove_legacy_layout};
pub use target::running_target;
