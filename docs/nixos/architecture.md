# How RustyFiles fits in DAW-OS

This fork adds a Nix package, a Windows Explorer look that works on Linux, and read-only system defaults. [DAW-OS](https://github.com/SannyGrooves/Nix-DAW-OS) puts the result on its image. Everything else is [upstream RustyFiles](https://github.com/gelenmedya/rustyfiles).

## From this fork to the image

```mermaid
flowchart LR
  fork["This fork<br/>crates/ + Cargo.lock"] --> package["nix/package.nix"]
  package --> flake["flake.nix<br/>package and dev shell"]
  package --> module["DAW-OS<br/>modules/file-manager.nix"]
  profile["DAW-OS profile.json<br/>fileManager"] --> module
  lock["DAW-OS flake.lock<br/>pinned commit of this fork"] --> module
  module --> live["Live ISO"]
  live --> installed["Installed system"]
```

DAW-OS does not use this fork's `flake.nix`. It takes the source at a pinned commit and builds `nix/package.nix` with its own nixpkgs, so there is one set of libraries on the image. `flake.lock` here names the same nixpkgs release, so a build here is the same build.

What the DAW-OS module does with the package:

| Part | How |
|---|---|
| Opens folders | `xdg.mime.defaultApplications."inode/directory"` in `/etc/xdg/mimeapps.list` |
| `Meta+E` | `X-KDE-Shortcuts` in a copy of the desktop entry; taken out of Dolphin's copy |
| "Show in folder" | the package's D-Bus service for `org.freedesktop.FileManager1` |
| Explorer look | `/etc/xdg/rustyfiles/settings.toml` ([system defaults](theme-gui.md#system-defaults)) |

## Folders

```text
├── nix/package.nix            the package: libraries, helper programs, menu entry, icons, licence
├── nix/module.nix             programs.rustyfiles, for NixOS systems other than DAW-OS
├── flake.nix, flake.lock      the package, the module and a dev shell
├── docs/nixos/                these pages
├── Cargo.toml, Cargo.lock     the workspace; Cargo.lock pins crates and Git sources
├── crates/
│   ├── rf-app/                the program and its interface
│   │   ├── src/lib.rs             start-up and command line
│   │   ├── src/linux_stubs.rs     empty versions of the Windows-only interface parts
│   │   ├── src/file_manager_service.rs   "Show in folder" for other programs (this fork)
│   │   ├── src/linux_desktop.rs   tray icon, taskbar progress and global keys, over D-Bus (this fork)
│   │   ├── src/linux_drag.rs      dragging files (this fork)
│   │   ├── src/icon_theme.rs      icon themes, the desktop's own among them
│   │   ├── src/icons.rs           which icon a file or folder gets
│   │   ├── src/settings.rs        what a changed setting does; font
│   │   └── src/i18n_en.rs         English texts
│   ├── rf-linux/              everything that talks to Linux
│   │   ├── src/platform.rs        colours, drives, programs, trash, windows
│   │   ├── src/ops.rs             copy, move, delete
│   │   ├── src/devices.rs         drives and mounting, through udisksctl
│   │   ├── src/gvfs.rs            network places, through gio
│   │   ├── src/ftp.rs             FTP servers (this fork)
│   │   ├── src/indexer.rs, nameindex.rs   the index of file names (this fork)
│   │   ├── src/servicemenu.rs     commands of KDE programs in the right-click menu (this fork)
│   │   ├── src/convert_video.rs   converting video, through ffmpeg (this fork)
│   │   ├── src/thumbnails.rs      thumbnails, shared with other Linux programs
│   │   └── src/stubs.rs           Windows features that are empty here, and a few that are not
│   ├── rf-win/                the same for Windows; rf-linux borrows its SFTP and search matcher
│   ├── rf-settings/           settings: values, defaults, file
│   │   └── src/system_defaults.rs   defaults of the system (this fork)
│   ├── rf-ui/                 widgets and built-in icons
│   │   ├── src/explorer_icons.rs    toolbar glyphs of the Explorer look (this fork)
│   │   └── assets/icons-explorer/   those glyphs, from Fluent UI System Icons (MIT)
│   ├── rf-core/ rf-archive/ rf-convert/ rf-jxl/ rf-nearby/ rf-i18n/   shared by all systems
│   ├── rf-player/ rustdecoder/    media; the video parts need Windows
│   ├── rf-dialog/ rf-elevate/ rf-glass/ rf-launcher/ rf-shellguard/ rf-startup/   Windows
│   └── rf-mac/                macOS, outside this workspace
├── macos/                     the macOS app
├── fuzz/ tools/ vendor/       fuzz tests, helper scripts, a changed copy of Velopack (Windows updates)
└── docs/                      upstream's own documents
```

## Crates in the Linux program

```mermaid
flowchart TD
  app["rf-app<br/>program and interface"] --> ui["rf-ui<br/>widgets, icons"]
  app --> settings["rf-settings"]
  app --> linux["rf-linux<br/>Linux layer"]
  app --> archive["rf-archive"]
  app --> nearby["rf-nearby"]
  app --> convert["rf-convert"]
  app --> core["rf-core<br/>shared types and logic"]
  settings --> linux
  settings --> i18n["rf-i18n<br/>languages"]
  settings --> core
  i18n --> core
  linux --> core
  linux --> convert
  convert --> jxl["rf-jxl"]
  app --> gpui["rf-gpui<br/>window and drawing: Wayland, X11, Vulkan, OpenGL"]
```

`rf-app` also links `rf-dialog`, `rf-player` and `rustdecoder`; they do little or nothing on Linux.

**One name for two layers.** The interface calls the system through the name `rf_win`. On Linux that name is `rf-linux`, which has the same modules and functions. A Windows feature without a Linux version is an empty function in `stubs.rs`, so the interface compiles without changes. An upstream change that adds a function to `rf-win` only will therefore break the Linux build until `rf-linux` has it too.

## While it runs

- One process shows all windows; a second start hands its folder to the first one.
- With `run_in_background = false`, as in DAW-OS, the process ends with its last window. Then `Meta+Space` works while a window is open.
- "Show in folder" starts a second, short process without a window (`rustyfiles --file-manager-service`). It opens the program that the user chose for folders and ends after 20 quiet seconds.
- There is no updater on Linux. A new version comes with a new image or a rebuild.
