# Typologym

## Install

Typologym builds from source on the machine that runs it, and installs as a service on port 8976.
It runs on Linux with systemd or OpenRC.

You need Rust through [rustup](https://rustup.rs), which installs the toolchain that `rust-toolchain.toml` names, and trunk, which builds the web interface:

    cargo install trunk --locked

Run the install script as your normal user from the repository root:

    ./install.sh

The script builds as you, prints what it is about to install, and calls `sudo` for the copy and the service commands.
It installs the binary to `/usr/local/bin/typologym`, the web interface and the corpus to `/usr/local/share/typologym/`, and keeps the player data in `/var/lib/typologym`.
The service starts right away and again at every boot, and it runs as the user who ran the script.
Open <http://localhost:8976> in a browser.

`./install.sh --lan` installs in homeserver mode: the service listens on every network interface, and the other machines on your network open `http://<host>:8976`.
`./install.sh --dry-run` prints every command it would run and runs none of them.

To upgrade, pull the new version and run `./install.sh` again.
The player data stays.

To uninstall, run `./uninstall.sh`.
It keeps `/var/lib/typologym`, and `./uninstall.sh --purge` deletes that too.

Under systemd, errors show in `journalctl -u typologym`.
Under OpenRC the service output goes nowhere, so stop the service and run `typologym` in a terminal to see its errors.

If trunk finds no `wasm-opt` build for your machine, which can happen on a Raspberry Pi, set `data-wasm-opt="0"` on the `rust` link in `crates/web/index.html` and run the script again.

### A dedicated user

The service can run as a user of its own instead of yours.
The script never creates one, so create it by hand first, for example:

    sudo useradd --system --no-create-home --shell /usr/sbin/nologin typologym
    ./install.sh --user typologym

## License

Licensed under either of

- Apache License, Version 2.0 ([LICENSE-APACHE](LICENSE-APACHE) or <https://www.apache.org/licenses/LICENSE-2.0>)
- MIT license ([LICENSE-MIT](LICENSE-MIT) or <https://opensource.org/licenses/MIT>)

at your option.

The texts in `corpus/` are adapted from Wikipedia and licensed under CC BY-SA 4.0, see [`corpus/README.md`](corpus/README.md).

### Contribution

Unless you explicitly state otherwise, any contribution intentionally submitted
for inclusion in the work by you, as defined in the Apache-2.0 license, shall be
dual licensed as above, without any additional terms or conditions.
