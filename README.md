# Soulution

> Offline-first structured problem solving built with **Rust**, **GPUI**, and **portable Markdown** storage.

Soulution guides you through a 6-step structured problem-solving workflow:

1. **Define** the problem
2. **List** all possible solutions (even the bad ones)
3. **Evaluate** pros and cons of each solution
4. **Choose** the best or most practical solution
5. **Plan** concrete steps to carry it out
6. **Review** your chosen solution and action plan

Every problem is stored as an individual, human-readable `.md` file with YAML frontmatter (defaulting to `~/Documents/Soulution`, configurable in Settings). See [docs/storage-spec.md](docs/storage-spec.md) for the full storage specification.

*(The legacy React + Firebase v1 web app is archived at tag `archive/web-v1` and branch `archive/react-firebase`.)*

## Running & Building

```sh
cargo test -p soulution-core     # Run storage, round-trip, and property tests
cargo clippy --workspace --all-targets
cargo build                      # Build debug binary
cargo build --release            # Build release binary
cargo run                        # Launch Soulution
cargo run -- --dir /tmp/problems # Launch against a custom directory
```

On Debian/Ubuntu Linux, ensure GPUI's native link libraries are installed:

```sh
sudo apt-get install libwayland-dev libxcb1-dev libxkbcommon-dev libxkbcommon-x11-dev libfontconfig1-dev libvulkan-dev
```
