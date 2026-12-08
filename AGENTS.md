# Working on Soulution

Soulution is an offline-first desktop application for structured 6-step problem solving, built in **Rust** with **GPUI** and **portable Markdown storage**.

The legacy React + Firebase web application is archived at tag `archive/web-v1` and branch `archive/react-firebase`.

## Toolchain & Commands

The Rust toolchain is pinned in `rust-toolchain.toml`. Run commands from the repository root:

```sh
cargo test -p soulution-core         # Fast headless unit, round-trip, and property tests
cargo clippy --workspace --all-targets -- -D warnings
cargo build                          # Debug build (requires GPUI system libs)
cargo build --release                # Release build
cargo run                            # Launch app (uses configured folder or ~/Documents/Soulution)
cargo run -- --dir /tmp/test-md      # Launch app against a temporary problems folder
```

### Linux Build Prerequisites

GPUI on Linux links against Wayland/X11, `xkbcommon`, `fontconfig`, and Vulkan (`libwayland-dev`, `libxcb1-dev`, `libxkbcommon-dev`, `libxkbcommon-x11-dev`, `libfontconfig1-dev`, `libvulkan-dev`).

## Repository Layout

- `docs/storage-spec.md` — Authoritative specification for the Markdown file format, parsing tolerance, and persistence guarantees.
- `assets/` — Brand SVG assets carried forward from v1 (`logo.svg`, `logo-inversed.svg`).
- `crates/soulution-core/` — Pure-Rust domain model (`model`) and Markdown parser/serializer/repository/config (`storage`), tested independently without GUI dependencies.
- `src/ui/` — GPUI application shell, adaptive Light/Dark theme using Soulution brand colors (`#0085FF` → `#00B2FF`), left-hand problem list sidebar, 6-step problem-solving wizard, inline editable text inputs, and folder settings view.

## Engineering Rules

- **Storage spec first**: Any change to the Markdown schema, parser, or serializer must stay consistent with `docs/storage-spec.md` and preserve backwards compatibility via the `schema` frontmatter version.
- **No regex Markdown parsing**: Parse Markdown bodies using an AST/event parser (`pulldown-cmark`), never ad-hoc regexes.
- **Never crash on bad or hand-edited files**: File loading must return structured `Result`/warning diagnostics rather than panicking. Unknown YAML frontmatter keys and unrecognized Markdown sections (e.g., external `## Notes`) must be preserved verbatim across saves.
- **Atomic writes only**: Always write `.md` files via a temporary file in the target directory followed by an atomic rename so crashes or cloud-sync tools never observe truncated files.
- **Keep the 6-step wizard intact**: Maintain the 6 structured problem-solving steps (`Define` → `List` → `Evaluate` → `Choose` → `Plan` → `Review`) and automatic save on step/edit transitions.
- **Verify before finishing**: Run `cargo test`, `cargo clippy --all-targets`, and `cargo build` after code changes.
