# Building from source

There are no releases yet, so building from source is how to run Porthmos.

Requires a Rust toolchain supporting the 2024 edition (stable is fine).

```sh
cargo build --release
```

The binary is written to `target/release/porthmos-gui`.

The F4 terminal hand-off passes a saved profile password to `ssh` by itself
when `ssh` is OpenSSH 8.4 or newer; no extra program is needed. With an older
`ssh`, install [`sshpass`](https://linux.die.net/man/1/sshpass) to get the same
on Linux and macOS, or `ssh` asks for the password again.

## Platforms

Porthmos builds on Linux, macOS and Windows. Settings and state live in
different folders on Windows; see [Configuration](configuration.md).
