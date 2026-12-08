# Soulution Markdown Storage Specification (Schema v1)

## 1. Goals

Soulution stores every problem as an individual, human-readable, portable Markdown file (`.md`). This design provides:

1. **Portability & Longevity**: Problems can be opened, searched, backed up, or edited in any text editor (Obsidian, VS Code, Vim, etc.).
2. **Offline-First & Zero-Backend Sync**: Plain-text files work cleanly with Git, Syncthing, iCloud Drive, and Dropbox without binary database conflict corruption.
3. **Fault-Tolerant Parsing**: The application must never panic or crash due to missing sections, hand-edited Markdown, or unrelated `.md` files in the directory.
4. **Lossless External Edits**: Unknown YAML frontmatter keys and unrecognized Markdown sections added outside Soulution are preserved verbatim on save.
5. **Crash-Safe Persistence**: All writes are atomic (write-temp-then-rename in the same directory).

---

## 2. Directory & Configuration

- **Default directory**: `~/Documents/Soulution` (resolved via the user's platform Documents directory, falling back to `$HOME/Documents/Soulution` or `./Soulution` if unavailable).
- **User-defined setting**: Users can change the storage folder inside the app's Settings view. The setting is persisted in the platform configuration directory:
  - Linux: `$XDG_CONFIG_HOME/soulution/config.toml` (or `~/.config/soulution/config.toml`)
  - macOS: `~/Library/Application Support/com.soulution.app/config.toml`
  - Windows: `%APPDATA%\soulution\config.toml`
- **CLI override**: Launching with `--dir <PATH>` overrides the configured directory for that session without overwriting `config.toml`.
- **Directory creation**: If the configured directory does not yet exist, Soulution creates it automatically when initializing or saving.

### `config.toml` Format

```toml
storage_dir = "/home/user/Documents/Soulution"
```

---

## 3. File Naming & Identity

- Each problem is stored in a single top-level `.md` file inside the storage directory.
- **Authoritative identity** is the `id` field inside the YAML frontmatter (a 26-character ULID generated on creation), **not** the filename.
- **Initial filename format**: `YYYY-MM-DD-<slug>-<shortid>.md`
  - `YYYY-MM-DD`: UTC creation date.
  - `<slug>`: Lowercase ASCII slug derived from the initial problem title (alphanumeric + `-`, max 48 chars; defaults to `untitled` if empty).
  - `<shortid>`: Last 6 lowercase characters of the ULID to guarantee uniqueness.
- **Filename stability**: Once a file is created on disk, its path is kept stable across title edits so external links, Git history, and cloud sync tools are not disrupted. (If a user renames the file externally, Soulution continues to identify it by frontmatter `id`.)

---

## 4. Canonical File Format (Schema v1)

A Soulution file consists of an optional YAML frontmatter block delimited by `---` lines, followed by a CommonMark body:

```markdown
---
schema: 1
id: 01J9X7K2M4P6Q8R0S2T4V6W8Y0
created: 2026-12-08T10:15:00Z
updated: 2026-12-08T10:26:52Z
solved: 2026-12-08T10:25:10Z
---

# How should we store Soulution data offline?

## Solutions

### Markdown files with YAML frontmatter

#### Pros
- Portable and human-readable in any editor
- Works with Git, Syncthing, iCloud, and Obsidian

#### Cons
- Requires a tolerant parser for manual edits

### SQLite database

#### Pros
- Atomic transactions and fast indexed queries

#### Cons
- Opaque binary file, poor cloud-folder sync

## Chosen Solution

Markdown files with YAML frontmatter

## Plan

1. Define the canonical Markdown schema
2. Implement a tolerant AST-based parser in Rust
3. Add round-trip property tests
```

### 4.1 Frontmatter Fields

| Key | Type | Required on Write | Default / Fallback on Read |
| --- | --- | --- | --- |
| `schema` | integer (`1`) | Yes | `1` (used to recognize Soulution files; see §5.1) |
| `id` | string (ULID) | Yes | Generated deterministically or freshly on next save |
| `created` | RFC 3339 UTC timestamp | Yes | File `created` / `mtime`, or `updated`, or current UTC time |
| `updated` | RFC 3339 UTC timestamp | Yes | File `mtime`, or `created`, or current UTC time |
| `solved` | RFC 3339 UTC timestamp (optional) | Only when solved | `None` (omitted when null) |
| *(any other key)* | YAML value | Preserved verbatim | Stored in `extra_frontmatter` map and emitted on save |

### 4.2 Canonical Body Sections

1. **Title (`# ...`)**: First H1 heading in the document. Represents Step 1 (*Define the problem*).
2. **`## Solutions`**: Contains zero or more candidate solutions (Steps 2 & 3: *List* & *Evaluate*).
   - Each solution begins with an H3 heading (`### <Solution Title>`).
   - Within a solution:
     - `#### Pros` followed by an unordered list (`- ...`) of pro items.
     - `#### Cons` followed by an unordered list (`- ...`) of con items.
   - Empty `#### Pros` or `#### Cons` subsections may be omitted on write to keep files clean.
3. **`## Chosen Solution`**: Contains a single paragraph with the chosen solution's title (Step 4: *Choose*). Omitted on write if no solution is chosen yet.
4. **`## Plan`**: Contains an ordered list (`1. ...`) of action steps (Step 5: *Plan*). Omitted on write if the plan is empty.
5. **Extra Sections**: Any other H2 (or non-standard) sections present in the file (e.g., `## Notes`, `## References`) are captured verbatim as raw Markdown and appended at the bottom on save so external edits are never lost.

---

## 5. Parsing & Tolerance Rules

Soulution parses Markdown bodies using **`pulldown-cmark`** (CommonMark event stream + byte-offset spans), never regexes.

### 5.1 Identifying Soulution Files vs. Unrelated Markdown Files

When scanning the storage directory, Soulution reads all `*.md` files (non-recursively, ignoring hidden dotfiles like `.DS_Store` or `.tmp` files):
- A file is recognized as a Soulution problem if it has valid YAML frontmatter containing `schema`, **or** if it contains at least an H1 title plus one recognized Soulution H2 section (`Solutions`, `Chosen Solution`, `Plan`).
- Unrelated `.md` files (e.g., `README.md` in a shared folder) are **skipped with a non-fatal diagnostic**, never causing an exception or blocking the app.
- Files with malformed YAML frontmatter or unreadable UTF-8 produce a non-fatal `LoadWarning` reported in the UI while all other valid problems still load normally.

### 5.2 Tolerant Reading (Postel's Law)

- **Line endings**: Both LF (`\n`) and CRLF (`\r\n`) are accepted; canonical output uses LF (`\n`).
- **Heading matching**: Section names (`Solutions`, `Pros`, `Cons`, `Chosen Solution`, `Plan`) are matched **case-insensitively** after trimming whitespace.
- **List styles**: Both `-`, `*`, `+` unordered markers and `1.`, `1)` ordered markers are accepted.
- **Missing sections**: Any missing section defaults cleanly to empty (`""`, `None`, or `Vec::new()`).
- **Duplicate solution titles**: Allowed in memory (each `Solution` is addressed by index inside the app rather than relying on title uniqueness).
- **Solved timestamp normalization**: If `chosen_solution` is non-empty and `solved` is `None`, `solved` is populated on save (matching v1 behavior). Clearing `chosen_solution` does not crash and preserves or clears `solved` cleanly.

### 5.3 Escaping & Single-Line Sanitization

Because Soulution's UI inputs are single-line plain text:
- On write, control newlines (`\r`, `\n`) inside single-line values are collapsed to spaces and trimmed.
- Leading characters or inline sequences that would alter CommonMark structure (e.g., leading `#`, `- `, `* `, `+ `, `> `, `1. `, backslashes, or inline formatting tokens like `` ` ``, `*`, `_`, `[`, `]`, `<`, `>`) are escaped cleanly on serialization and unescaped via the `pulldown-cmark` AST text events on parse.
- Round-trip property tests (`proptest`) verify that arbitrary Unicode strings survive `parse(serialize(problem)) == problem` without loss or structural corruption.

---

## 6. Atomic Persistence & Ordering

- **Atomic writes**: Every save writes UTF-8 bytes to a temporary file inside the same storage directory (`.soulution-tmp-*`) via `tempfile::NamedTempFile`, flushes it, and atomically replaces the target path via `persist()`.
- **Deletion**: Deleting a problem removes its `.md` file from disk.
- **Sorting**: The sidebar lists problems sorted by `updated` descending (most recently updated first), with `created` descending and `id` as deterministic tie-breakers.
- **Wizard Step Resume Inference**: Opening an existing problem jumps to the most relevant step (matching v1):
  1. If `chosen_solution` is set and `plan` is non-empty → Step 6 (**Review**)
  2. Else if `chosen_solution` is set → Step 5 (**Plan**)
  3. Else if `solutions` is non-empty and any solution has pros or cons → Step 4 (**Choose**)
  4. Else if `solutions` is non-empty → Step 3 (**Evaluate**)
  5. Else if `title` is non-empty → Step 2 (**List**)
  6. Otherwise → Step 1 (**Define**)

---

## 7. Migration from Legacy Firestore (v1)

Legacy Firestore documents (see tag `archive/web-v1`) map directly to Schema v1:

| Legacy Firestore Field | Markdown Schema v1 |
| --- | --- |
| `id` | Frontmatter `id` |
| `uid` | *(omitted — single-user local storage)* |
| `Title` | `# <Title>` |
| `Solutions[].Title` | `### <Title>` under `## Solutions` |
| `Solutions[].Pros` | `#### Pros` bullet list |
| `Solutions[].Cons` | `#### Cons` bullet list |
| `Solution` | `## Chosen Solution` paragraph |
| `Plan` | `## Plan` ordered list |
| `CreatedDate` | Frontmatter `created` (ISO-8601 UTC) |
| `LastUpdatedDate` | Frontmatter `updated` (ISO-8601 UTC) |
| `SolvedDate` | Frontmatter `solved` (ISO-8601 UTC) |
