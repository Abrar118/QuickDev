<p align="center">
  <img src="assets/icon.svg" width="96" alt="QuickDev app icon">
</p>

<p align="center">
  <img src="assets/logo.svg" width="380" alt="QuickDev logo">
</p>

# QuickDev

[![crates.io](https://img.shields.io/crates/v/quickdev?logo=rust)](https://crates.io/crates/quickdev)
[![npm](https://img.shields.io/npm/v/@panda-orion/quickdev?logo=npm)](https://www.npmjs.com/package/@panda-orion/quickdev)
[![release](https://img.shields.io/github/v/release/Abrar118/QuickDev)](https://github.com/Abrar118/QuickDev/releases)
[![license](https://img.shields.io/github/license/Abrar118/QuickDev)](LICENSE)

A cross-platform CLI tool that saves and launches your project's terminal tabs and applications with a single command. Define your terminal layout and apps per project, then `quickdev launch` opens everything at once.

## Why QuickDev?

Every time you start working on a project, you open the same terminals, navigate to the same directories, run the same commands, and launch the same apps. QuickDev eliminates that repetition. Configure once, launch instantly.

## Features

- **Terminal tabs** with custom working directories and startup commands
- **Application launching** with automatic tool detection (VS Code, Cursor, Zed)
- **Capture running apps** (macOS) into your project config with `quickdev capture`
- **Interactive mode** with [fzf](https://github.com/junegunn/fzf) for adding, removing, and selectively launching items
- **Per-project config** stored as a human-readable, machine-local `.quickdev.toml` in your project root
- **Global project index** so you can launch any project from anywhere
- **Config templates** to clone one project's setup to another
- **Diagnostics** with `quickdev doctor`, `validate`, and `prune` to keep configs healthy (`--json` for CI)
- **Shell completion** for bash, zsh, fish, and PowerShell, including your project and item names
- **Recent-first ordering**: `list` and the project picker put the projects you launched most recently on top
- **Cross-platform** support for macOS, Linux, and Windows

## Installation

### Option 1: Download Pre-built Binary (Recommended)

Download the latest binary for your platform from the [Releases page](https://github.com/Abrar118/QuickDev/releases).

| Platform | File |
|----------|------|
| macOS (Apple Silicon) | `quickdev-macos-aarch64.tar.gz` |
| macOS (Intel) | `quickdev-macos-x86_64.tar.gz` |
| Linux (x86_64) | `quickdev-linux-x86_64.tar.gz` |
| Linux (ARM64) | `quickdev-linux-aarch64.tar.gz` |
| Windows (x86_64) | `quickdev-windows-x86_64.zip` |

Then extract and move to your PATH:

```bash
# macOS / Linux
tar xzf quickdev-*.tar.gz
sudo mv quickdev /usr/local/bin/

# Windows (PowerShell)
Expand-Archive quickdev-windows-x86_64.zip -DestinationPath .
Move-Item quickdev.exe C:\Windows\System32\
```

### Option 2: Install via a Package Manager

**Cargo** (builds from source; requires a [Rust](https://rustup.rs/) toolchain):

```bash
cargo install quickdev
```

**npm** (downloads the prebuilt binary; requires network access at install):

```bash
npm install -g @panda-orion/quickdev
```

### Option 3: Build from Source

Requires [Rust](https://rustup.rs/) 1.85+.

```bash
git clone https://github.com/Abrar118/QuickDev.git
cd QuickDev
cargo install --path .
```

This installs the `quickdev` binary to `~/.cargo/bin/`. Make sure `~/.cargo/bin` is in your `PATH` (it is by default with rustup).

### Optional: Install fzf

[fzf](https://github.com/junegunn/fzf) enables interactive features (selection pickers for launch, add, remove, and project switching). QuickDev works without it, but the interactive modes require it.

```bash
# macOS
brew install fzf

# Linux
sudo apt install fzf

# Windows
choco install fzf
```

### Verify installation

```bash
quickdev --help
```

### Optional: Desktop UI

A [GPUI](https://www.gpui.rs) desktop app ships alongside the CLI. It reads and writes the same `.quickdev.toml` files and global index, so the two can be used interchangeably. It is opt-in so the default install stays light:

```bash
cargo install quickdev --features gui   # installs the `quickdev-gui` binary
quickdev-gui
```

Releases newer than v0.7.1 also carry prebuilt GUI archives, separate from the CLI: `quickdev-gui-macos-aarch64.tar.gz`, `quickdev-gui-macos-x86_64.tar.gz`, `quickdev-gui-linux-x86_64.tar.gz`, `quickdev-gui-linux-aarch64.tar.gz` and `quickdev-gui-windows-x86_64.zip`. Extract and put `quickdev-gui` on your PATH. The Linux builds support Wayland and X11, and include `quickdev-gui.desktop` and `icon.svg` for the launcher setup below.

![QuickDev desktop UI: project list, node canvas of terminals and apps, and activity log](assets/screenshots/canvas.png)

Building the desktop UI needs Rust 1.100 or newer (`rustup update stable`); the CLI alone still builds on 1.85. On Linux the Wayland backend is built by default; use `--features gui-x11` for X11 (needs `libxkbcommon-x11` development files). Other platform dependencies are listed in the [GPUI docs](https://www.gpui.rs).

To add QuickDev to your app launcher or dock on Linux, copy `assets/icon.svg` to `~/.local/share/icons/hicolor/scalable/apps/quickdev.svg` and `packaging/linux/quickdev-gui.desktop` to `~/.local/share/applications/`, then run `gtk-update-icon-cache -f -t ~/.local/share/icons/hicolor` so a stale icon cache does not hide the icon.

- **Path pickers**: Browse buttons open the system file dialog for project, terminal and app paths
- **Projects sidebar**: recent-first, with health dots; add, deregister (optionally deleting the config), prune, and a Doctor check
- **Canvas**: per project, a node-and-edge graph of project → working directory → terminals, and project → apps. Terminals sharing a directory share a node. Drag to pan; click nodes to pick what to launch
- **Items**: checklist of terminals and apps; add, edit (tick one, then Edit selected) or remove them
- **Launch**: all, selected, or dry run, with per-item results in the activity log
- **Validate** and the global **emulator** setting (click to cycle)

`quickdev capture` and `quickdev edit` (raw TOML in your editor) remain CLI-only; the UI edits terminals and apps through forms.

### Optional: Enable shell completion

Add one line to your shell's startup file, then open a new shell:

```bash
echo 'source <(quickdev completions zsh)' >> ~/.zshrc                     # zsh
echo 'source <(quickdev completions bash)' >> ~/.bashrc                   # bash
echo 'quickdev completions fish | source' >> ~/.config/fish/config.fish   # fish
```

```powershell
Add-Content $PROFILE 'quickdev completions powershell | Out-String | Invoke-Expression'
```

`TAB` then completes subcommands, flags, project names (`quickdev launch <TAB>`),
the current project's terminal and app names (`quickdev remove terminal <TAB>`),
and emulator names. Completions are generated by the installed binary each time,
so they never go stale after an upgrade.

## Quick Start

```bash
# 1. Navigate to your project
cd ~/Code/my-project

# 2. Initialize QuickDev
quickdev init

# 3. Add terminals
quickdev add terminal server . --command "npm run dev"
quickdev add terminal logs ./logs
quickdev add terminal tests . --command "npm test"

# 4. Add applications
quickdev add app Cursor /Applications/Cursor.app --args "."

# 5. Launch everything
quickdev launch --all
```

Or use the interactive mode:

```bash
# Interactive add — prompts for type, path, name, command
quickdev add

# Interactive launch — pick which items to open
quickdev launch

# Interactive remove — pick which items to delete
quickdev remove
```

## Commands

### `quickdev init`

Initialize a new project in the current directory. Creates `.quickdev.toml` and registers the project in the global index.

```bash
quickdev init                    # Create empty config
quickdev init --from my-api      # Clone config from another project
```

If a `.quickdev.toml` already exists but isn't registered (e.g., you cloned a repo that has one), `quickdev init` will re-register it instead of erroring.

### `quickdev launch`

Launch terminals and applications for a project.

```bash
quickdev launch                  # Interactive picker (select items with fzf)
quickdev launch my-api           # Interactive picker for a project by name
quickdev launch --all            # Launch everything without picker
quickdev launch my-api --all     # Launch everything for a named project
quickdev launch server db        # Launch named items or groups of the current project
quickdev launch my-api backend   # Launch named items or groups of a named project
quickdev launch --dry-run        # Preview what would launch without opening anything
```

When run without `--all`, an fzf multi-select picker appears — whether you launch the current project or name one explicitly. Use `TAB` to toggle items and `ENTER` to launch. If only one item is configured, it launches directly.

Naming terminals, applications or [groups](#groups) launches just those, without the picker (fzf is not needed). If the first argument is not a project name but is an item or group of the current directory's project, every argument is treated as an item; a project name wins when both match. An unknown name launches nothing.

`launch` exits non-zero if any item fails to launch. The launch time is still recorded when at least one item started.

Application `args` support placeholders like `{root}`, `{name}`, and `{cwd}` — see [Application argument placeholders](#application-argument-placeholders).

### `quickdev list`

Show every registered project with its terminals (directory, emulator, startup
command) and apps (what they open, app path). The most recently launched projects
come first.

```bash
quickdev list
```

Output:

```
Projects  2
──────────────────────────────────────────────────────────────
● my-api  ~/Code/my-api  · launched 2h ago

  Terminals 2
    server  .       kitty  $ npm run dev
    logs    ./logs  auto

  Apps 1
    Cursor  → ~/Code/my-api  /Applications/Cursor.app
──────────────────────────────────────────────────────────────
✗ old-site  ~/Code/old-site
  path missing
──────────────────────────────────────────────────────────────
```

Projects whose directory no longer exists are marked `path missing`; a directory that exists but has lost its `.quickdev.toml` is marked `.quickdev.toml missing`.

Flags:

```bash
quickdev list --missing    # Only projects whose path or .quickdev.toml is missing
quickdev list --json       # Machine-readable JSON array (scriptable)
```

Unknown project names get a suggestion: `quickdev launch my-ap` → `did you mean 'my-api'?`

### `quickdev add`

Add terminals or applications to the current project.

**Interactive mode** (no arguments):

```bash
quickdev add
```

Prompts you to select Terminal or Application, then walks you through the fields. The terminal emulator picker lists the emulators installed on your machine first, marked `(installed)`. For applications on macOS, it scans `/Applications` and lets you pick from an fzf list.

**Direct mode:**

```bash
# Add a terminal
quickdev add terminal <name> <path> [--command "..."] [--emulator ghostty]

# Add an application
quickdev add app <name> <path> [--args "." "--flag"]
```

Examples:

```bash
quickdev add terminal server .                         # Shell in project root
quickdev add terminal dev . --command "npm run dev"    # Run command on open
quickdev add terminal logs ./logs                      # Shell in subdirectory
quickdev add app Cursor /Applications/Cursor.app --args "."
quickdev add app Firefox /usr/bin/firefox
```

### `quickdev remove`

Remove terminals or applications from the current project.

**Interactive mode** (no arguments):

```bash
quickdev remove
```

Opens an fzf multi-select picker showing all configured items. Use `TAB` to toggle and `ENTER` to confirm removal.

**Direct mode:**

```bash
quickdev remove terminal <name>
quickdev remove app <name>
```

### `quickdev edit`

Open the project config in your `$EDITOR`.

```bash
quickdev edit                    # Edit project .quickdev.toml
quickdev edit --global           # Edit global config
```

Falls back to `vi` if `$EDITOR` is not set.

### `quickdev deregister`

Remove the current project from the global index.

```bash
quickdev deregister              # Remove from index, keep .quickdev.toml
quickdev deregister --delete     # Remove from index AND delete .quickdev.toml
```

### `quickdev validate`

Check the current project's `.quickdev.toml` for problems. Reports errors (terminal
paths that escape the project root or don't exist, duplicate terminal or application
names, unsupported emulators, an empty project name) and warnings (application paths
that don't exist, unknown `{placeholder}` tokens, unknown or misspelled keys, group
entries that name no item). Exits
non-zero if there are any errors.

```bash
quickdev validate
quickdev validate --json   # {"path", "valid", "errors", "warnings"}; exit status unchanged
```

### `quickdev prune`

Remove registrations from the global index whose project directory or `.quickdev.toml`
no longer exists.

```bash
quickdev prune
```

### `quickdev doctor`

Diagnose the global config and every registered project, printing a `✓`/`✗`/`⚠` summary.
A missing `fzf` is reported as a warning; a bad global config or any unhealthy project is
an error (non-zero exit).

```bash
quickdev doctor          # Report only
quickdev doctor --fix    # Create missing global config, prune dead registrations,
                         # and normalize project configs to canonical form
quickdev doctor --json   # {"ok", "global_config_ok", "fzf_available", "projects"}
```

### `quickdev capture`

Snapshot the macOS GUI apps you currently have running and add the ones you pick
into this project's `.quickdev.toml`:

```bash
quickdev capture        # interactive multi-select (requires fzf)
quickdev capture --all  # add all detected apps without prompting
```

Only running apps installed in `/Applications` or `~/Applications` are offered, and
apps already in your config are skipped. macOS only. The first run may prompt for
Automation/Accessibility permission so QuickDev can read the list of running apps via
System Events.

## Configuration

### Project Config — `.quickdev.toml`

Each project has a `.quickdev.toml` in its root directory.

QuickDev edits this file in place, so your comments and any keys it does not
recognize are preserved. Alongside it you will see an empty `.quickdev.toml.lock`
— a lock file QuickDev holds only while writing, so two commands running at once
cannot overwrite each other. It is machine-local and is left in place even after
`quickdev deregister --delete` (removing it could let two processes each think
they hold the lock). Add it to your `.gitignore` next to `.quickdev.toml`.

```toml
[project]
name = "my-api"

[[terminals]]
name = "server"
path = "."
command = "npm run dev"

[[terminals]]
name = "logs"
path = "./logs"

[[terminals]]
name = "database"
path = "."
command = "docker compose up"
emulator = "ghostty"

[[applications]]
name = "Cursor"
path = "/Applications/Cursor.app"
args = ["."]

[[applications]]
name = "Docker Desktop"
path = "/Applications/Docker.app"
```

#### Groups

An optional `[groups]` table saves sets of terminal and application names, usable as arguments to `quickdev launch`. `init --from` copies them.

```toml
[groups]
backend = ["server", "database"]
```

```bash
quickdev launch backend
```

#### Terminal fields

| Field | Required | Description |
|-------|----------|-------------|
| `name` | yes | Label for this terminal tab |
| `path` | yes | Working directory, relative to project root (e.g., `.`, `./src`) |
| `command` | no | Startup command to run when the terminal opens |
| `emulator` | no | Terminal emulator override: `"ghostty"`, `"terminal"`, `"gnome-terminal"`, `"ptyxis"`, `"kitty"`. Omit for auto-detect |

#### Application fields

| Field | Required | Description |
|-------|----------|-------------|
| `name` | yes | Application display name |
| `path` | yes | Executable or `.app` bundle path |
| `args` | no | Arguments passed to the application (e.g., `["."]` to open project root) |

#### Application argument placeholders

`args` entries support placeholders, substituted at launch time:

| Placeholder | Expands to |
|-------------|------------|
| `{root}`    | project root absolute path |
| `{config}`  | absolute path to the project's `.quickdev.toml` |
| `{name}`    | project name |
| `{cwd}`     | the directory you ran `quickdev` from |

A bare `"."` still means `{root}` (backward compatible). Placeholders are substituted as substrings, so `"{root}/README.md"` works.

```toml
[[applications]]
name = "Cursor"
path = "/Applications/Cursor.app"
args = ["{root}", "--reuse-window"]
```

For editor tools (VS Code / Cursor / Zed): if `args` are provided they are used as-is; otherwise the project root is opened by default.

### Global Config — `~/.config/quickdev/config.toml`

The global index lives in your platform's standard config directory:

| Platform      | Location                                                     |
| ------------- | ------------------------------------------------------------ |
| macOS / Linux | `$XDG_CONFIG_HOME/quickdev/config.toml` (default `~/.config`) |
| Windows       | `%LOCALAPPDATA%\quickdev\config.toml`                        |

Set `QUICKDEV_CONFIG` to use a different file. Versions before 0.5 kept it in
`~/Documents/quickdev/`; the first run of a newer version moves it automatically
and leaves the old file renamed to `config.toml.migrated`.

The global index is auto-managed (including each project's `last_launched`
time, which orders `list` and the picker). You can set a default terminal
emulator here:

```toml
emulator = "ghostty"

[[projects]]
name = "my-api"
path = "/Users/you/Code/my-api"

[[projects]]
name = "my-app"
path = "/Users/you/Code/my-app"
```

Edit with `quickdev edit --global`.

### Emulator Priority

When launching a terminal, QuickDev checks:

1. **Per-terminal** `emulator` field in `.quickdev.toml` (highest priority)
2. **Global** `emulator` in the [global config](#global-config--configquickdevconfigtoml)
3. **Auto-detect** (lowest priority)

Auto-detect prefers kitty on both macOS and Linux (it groups tabs in one
window). Without kitty, macOS uses Ghostty, then Terminal.app. Linux uses
Ptyxis, then gnome-terminal, konsole, alacritty and xterm; it never
auto-detects Ghostty, so set `emulator = "ghostty"` to use it there.

### Managing the default emulator

Set the global default terminal emulator without hand-editing the global config:

```bash
quickdev config set emulator ghostty   # ghostty | terminal | gnome-terminal | ptyxis | kitty
quickdev config get emulator
quickdev config unset emulator
```

## Terminal Emulator Support

| Emulator | macOS | Linux | Windows | Tabs |
|----------|-------|-------|---------|------|
| kitty | yes | yes | no | yes (via `--session`) |
| Ghostty | yes | yes | no | macOS: yes (≥ 1.3); Linux: no |
| Terminal.app | yes | - | - | yes |
| Ptyxis | - | yes | - | no (separate windows) |
| gnome-terminal | - | yes | - | yes (via `--load-config`) |
| Windows Terminal | - | - | yes | yes |
| PowerShell 7 | - | - | yes | no (separate windows) |
| konsole | - | yes | - | no |
| alacritty | - | yes | - | no |
| xterm | - | yes | - | no |

**Tab behavior:** When multiple terminals are configured, emulators that support tabbing open subsequent terminals as tabs in one window; otherwise each opens its own window. When tabbing isn't available QuickDev always falls back to separate windows rather than failing.

**macOS & Linux — kitty:** Opens all terminals as tabs in one window via a
generated `kitty --session` file, each tab in its own directory running its own
command. The mechanism is identical on both platforms. kitty is what auto-detect
picks first when it's installed; pin `emulator = "kitty"` to force it, or pin
another emulator to opt out.

**macOS — Ghostty:** With Ghostty 1.3+ (and `macos-applescript` enabled, the default), QuickDev drives Ghostty's AppleScript API to open all terminals as tabs in a single window, each in its own directory. macOS prompts once for the **Automation** permission; if it's denied or Ghostty is older, QuickDev falls back to separate windows.

**macOS — Terminal.app:** Opens tabs automatically when `AppleWindowTabbingMode = always` (QuickDev offers to set this on first use); otherwise it uses ⌘T via System Events, which needs the **Accessibility** permission. Falls back to separate windows if denied.

**Linux — gnome-terminal:** Opens all terminals as tabs in one window via `gnome-terminal --load-config`, each tab in its own directory running its own command. This is used when you set `emulator = "gnome-terminal"`, or when gnome-terminal is the only supported terminal installed (kitty and Ptyxis are both auto-detected ahead of it).

**Linux — Ptyxis & Ghostty:** Open one window per terminal (each with the correct directory and command). Neither CLI can open tabs that carry their own directory and command: Ptyxis treats `-d`/`-x` as last-wins and its cross-process `--tab` opens a new window; Ghostty (Linux/GTK) has no CLI tab action at all. Of the two, **Ptyxis** is auto-detected ahead of gnome-terminal (but behind kitty) — so on a machine with Ptyxis and no kitty, set `emulator = "gnome-terminal"` explicitly to get a single tabbed window. For Ptyxis or Ghostty, a terminal multiplexer (e.g. tmux or zellij) is the only route to single-window tabs and is not built in.

## Tool Detection

When launching applications, QuickDev auto-detects known tools and uses their CLI commands:

| Application | Detected by | CLI used | Behavior |
|-------------|-------------|----------|----------|
| VS Code | name/path contains "vscode", "Visual Studio Code", or path ends with `code.app` | `code` | Opens project root |
| Cursor | name/path contains "cursor" | `cursor` | Opens project root |
| Zed | name/path contains "zed" | `zed` | Opens project root |

Editors automatically receive the project root as an argument. Unknown applications are launched generically (via `open -a` on macOS, direct execution elsewhere).

Detection is used in two places, and they are deliberately not the same. Deciding
whether to *pass the project root* considers both the name and the path (the
table above). Deciding whether to *substitute the tool's CLI* (`code`, `cursor`,
`zed`) at launch time considers **the path only** — a wrapper such as a Flatpak,
Snap, or Squirrel `Update.exe` whose display name merely matches must run through
its own saved arguments, not through the editor CLI.

## Path Resolution

- **Terminal paths** are relative to the project root. `"."` means the project root, `"./src"` means the `src` subdirectory.
- **Application paths** are absolute. `~` expansion is supported (e.g., `~/bin/myapp`).
- **Application args** containing `"."` are replaced with the project root path at launch time.
- Paths that don't exist at launch time produce a warning but don't abort other items.

## Project Picker

If you run any command (`launch`, `add`, `remove`, `edit`) from a directory that doesn't contain a `.quickdev.toml` (or any parent), QuickDev shows an fzf picker with all registered projects, most recently launched first. Select one and the command proceeds as if you were in that directory.

If fzf is not installed, the command errors with a hint to install fzf.

## Tips

- **Config templates:** Set up one project's config, then use `quickdev init --from my-api` in new projects to get the same terminal/app layout.
- **Edit directly:** The `.quickdev.toml` file is plain TOML. You can edit it by hand — `quickdev edit` opens it in your editor.
- **Keep it local:** `.quickdev.toml` describes your personal machine (absolute app paths, your preferred emulator), so it's git-ignored by default rather than shared.
- **Colors:** Output is colored on a terminal and plain when piped. `NO_COLOR` and `CLICOLOR_FORCE` are honored, and an explicit `--color always|never` takes precedence over both.
- **Scripting:** All commands work non-interactively when given explicit arguments (e.g. `quickdev launch --all`, `quickdev add terminal dev .`). The `launch` picker activates whenever `--all` is omitted; `add`/`remove` pickers activate when their item arguments are omitted.

## Building from Source

```bash
git clone https://github.com/Abrar118/quickdev.git
cd quickdev
cargo build --release
```

The binary is at `target/release/quickdev`.

### Running Tests

```bash
cargo test
```

### Development

```bash
cargo run -- <subcommand>        # Run without installing
cargo fmt                        # Format code
cargo clippy                     # Lint
```

## License

Licensed under the [MIT License](LICENSE).
