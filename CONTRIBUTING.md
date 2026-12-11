# Contributing to Porthmos

Thanks for helping. Bug reports, feature ideas and pull requests are all welcome.

## Before you start

- **Bugs and ideas:** open an issue with the matching template.
- **Security problems:** do not open an issue. Follow the [security policy](SECURITY.md).
- **Larger changes:** open an issue first so we can agree on the approach before you write code.

Everyone taking part is expected to follow the [code of conduct](CODE_OF_CONDUCT.md).

## Setting up

You need a recent stable Rust toolchain. See
[Installing and uninstalling](documentation/general/installation.md) for building from source and
[Project layout](documentation/general/project-layout.md) for what each crate does.

```sh
git clone https://github.com/Smyrnis/porthmos.git
cd porthmos
git switch development
cargo run -p porthmos-gui
```

## Branches

Branch from `development` and open your pull request against `development`.
`main` only receives merges from `development` when a release is cut.

## Checks

CI runs these, so run them before you push:

```sh
cargo fmt --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo test -p porthmos-core --no-default-features
```

New behaviour and bug fixes come with a test.

## Code conventions

- **No comments.** No `//`, `///` or `//!` in `src/` or `tests/`. Use names and types that explain themselves.
- **Tests live next to the code.** A module with tests is a folder: code in `thing/mod.rs`, tests in `thing/tests.rs`. A crate's `tests/` directory holds integration tests only.
- **Dependencies point one way.** The core crates must not depend on a frontend. CI enforces this, so check the workspace layout before adding a dependency.
- **Secrets stay out of logs and `Debug` output.** Code that touches passwords, keys or the keyring needs strict tests: every failure path, and a check that nothing leaks.

## Commit messages

Use [Conventional Commits](https://www.conventionalcommits.org/):

```
<type>(<scope>): <short description>

<body>
```

- **type:** `feat`, `fix`, `refactor`, `test`, `docs`, `chore`, `perf` or `style`.
- **scope:** the area touched, lowercase, for example `gui`, `core`, `connection`.
- **description:** imperative, lowercase, no trailing period.
- **body:** what changed and why it was needed. Describe the change, not how you arrived at it ("address review comments" tells a future reader nothing).

## Pull requests

- Keep one concern per pull request.
- Fill in the template. Say what changed and why.
- Update the pages under `documentation/` when user-visible behaviour or keys change.
- Make sure CI is green.

## License

By contributing you agree that your work is released under the [MIT license](LICENSE).
