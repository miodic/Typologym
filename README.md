# Typologym

## Install

Typologym builds from source on the machine that runs it and installs two services: the server on port 8976, and the judge that runs coding submissions in a sandbox.
It runs on Linux with systemd or OpenRC.

### Quick start on Ubuntu and Linux Mint

    sudo apt install build-essential curl git
    curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh
    curl -LsSf https://astral.sh/uv/install.sh | sh

Open a new terminal so that `cargo` and `uv` are on your `PATH`, then:

    cargo install trunk --locked
    git clone https://github.com/miodic/Typologym.git
    cd Typologym
    ./install.sh

Open <http://localhost:8976> in a browser.

The rustup command comes from <https://rustup.rs>, and the uv command from <https://docs.astral.sh/uv/getting-started/installation/>.
On Gentoo or another distribution, install a C compiler, curl, and git with its package manager; the rest is the same, and the script detects OpenRC.

### Options

    ./install.sh --lan              # listen on every network interface, so other machines open http://<host>:8976
    ./install.sh --dry-run          # print every command, run none
    ./install.sh --user typologym   # run both services as an existing user instead of you
    ./uninstall.sh                  # remove Typologym and keep the player data
    ./uninstall.sh --purge          # also delete the player data
    ./uninstall.sh --dry-run        # print every command, run none

Run `./install.sh` as your normal user, never with sudo: it builds as you and calls `sudo` itself for the copy and the service commands.
To upgrade, run `git pull` and `./install.sh` again, and the player data stays.
The script never creates a user, so a dedicated one comes first:

    sudo useradd --system --no-create-home --shell /usr/sbin/nologin typologym

### Where the files go

    /usr/local/bin/typologym                      the server
    /usr/local/bin/typologym-judge                the judge
    /usr/local/share/typologym/site/              the web interface
    /usr/local/share/typologym/corpus/            the texts
    /usr/local/share/typologym/problems/          the coding problems
    /usr/local/share/typologym/python/            the CPython 3.13 that uv downloaded, used by the judge alone
    /etc/systemd/system/typologym.service         the server service, under systemd
    /etc/systemd/system/typologym-judge.service   the judge service, under systemd
    /etc/init.d/typologym                         the server service, under OpenRC
    /etc/init.d/typologym-judge                   the judge service, under OpenRC
    /run/typologym/judge.sock                     the socket between the server and the judge
    /var/lib/typologym/                           the player data, kept on upgrade and on uninstall without --purge

The build leaves the Python download in `target/python/` of the checkout, and `cargo clean` removes it.
Both services start at boot, the judge first, and both run as the user who ran the script.

### When something fails

    journalctl -u typologym           # server errors, under systemd
    journalctl -u typologym-judge     # judge errors, under systemd

Under OpenRC the service output goes nowhere, so stop a service and run it in a terminal to see its errors: `typologym` for the server, and `typologym-judge --python <path>` for the judge, with the interpreter path that `/etc/init.d/typologym-judge` names.
The judge checks its sandbox with a test submission at startup and exits with an error when the check fails.
While the judge is down, the text mode works and the code section says that the judge is unavailable.

If trunk finds no `wasm-opt` build for your machine, which can happen on a Raspberry Pi, set `data-wasm-opt="0"` on the `rust` link in `crates/web/index.html` and run the script again.

## Adding content

A text domain is a set of texts with its own topics, highscores, and statistics, such as the Wikipedia domain.
To add one, create a directory under `corpus/` with a `domain.toml` and the texts in `de/` and `en/`, as [`corpus/README.md`](corpus/README.md) describes, and run `./install.sh` again.

A code domain is a set of coding problems with its own achievements, such as `math`, `strings`, and `lists`.
To add one, create a directory under `problems/` with a `domain.toml` and one file per problem, as [`problems/README.md`](problems/README.md) describes, and run `./install.sh` again.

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
