# RustyFiles for NixOS

A fast file manager written in Rust, packaged for NixOS and Linux, with the look of Windows File Explorer. It is the default file manager of [DAW-OS](https://github.com/SannyGrooves/Nix-DAW-OS), and works on other NixOS systems too.

**This is an unofficial fork** of [gelenmedya/rustyfiles](https://github.com/gelenmedya/rustyfiles) by Özer Güzel (MIT licence), version 1.3.4-beta.2. The author does not make or support it, so please do not report problems of the NixOS version there. Upstream calls its Linux version experimental: read [what does not work yet](#what-does-not-work-yet) first.

<img alt="RustyFiles on DAW-OS: a dark window with tabs, an address bar, a toolbar, folders with blue glass icons and a preview pane" src="docs/nixos/images/desktop.png" width="100%">

## What this fork adds

- **A Nix package and a NixOS module.** `nix run` starts it, and it finds its libraries and helper programs by itself. `programs.rustyfiles.enable` installs it.
- **The Explorer look on Linux.** Toolbar pictures come from Microsoft's open-source [Fluent UI System Icons](https://github.com/microsoft/fluentui-system-icons) (MIT). No font, icon or logo of Windows is included.
- **It follows your desktop:** icon theme, font, accent colour, dark and light mode, on KDE Plasma and GNOME.
- **The parts that upstream has on Windows only,** rebuilt for Linux: sound and video, dragging, FTP, an index of your drives, the tray icon and more.
- **"Show in folder" from other programs**, such as your browser, opens the file manager that you chose.
- **Defaults for every user.** A system can set them in `/etc/xdg/rustyfiles/settings.toml`. Your own settings always win.

## Fixed in the last updates

New on 24 December 2026. None of these worked on Linux before:

| | Now |
|---|---|
| **Quick search** | `Meta+Space` (the Windows key and Space) opens it from any program on KDE Plasma. An index finds a name on all your drives at once |
| **Converting video** | To MP4 (H.264, HEVC or AV1), GIF, a single picture, or only its sound. Sound can become M4A too |
| **Rotating pictures** | To the left or right, from the right-click menu |
| **Columns** | Dimensions, date taken, camera, artist, album, title and more |
| **FTP** | Servers open like folders, and copying works in both directions |
| **Copying from SFTP servers** | `Ctrl+C` did nothing there |
| **Commands of KDE programs** | They are in the right-click menu, under **Show more options** |
| **On the desktop** | A tray icon, progress on the taskbar and the sounds of the desktop |
| **Colours** | All colours of your KDE colour scheme, when you turn that on |
| **Terminal as administrator** | With the shield beside **Open in terminal** |

| Quick search from any program | Convert a video |
|---|---|
| <img alt="The quick search window over the file manager, with files that match the word tone" src="docs/nixos/images/quick-search.png"> | <img alt="The right-click menu of a video, with nine formats under Convert" src="docs/nixos/images/convert.png"> |

With another colour scheme of KDE, the whole window follows:

<img alt="RustyFiles in dark red with light orange text, the colours of the desktop" src="docs/nixos/images/desktop-colours.png" width="100%">

Fixed on 23 December 2026:

| | Before | Now |
|---|---|---|
| **Sound and video** | DirectLook (`Space`) played without sound, and the preview pane did not play | Both play through PipeWire |
| **Large photos** | DirectLook showed a small version | The whole picture, turned the way the camera was held |
| **PDF files** | DirectLook called them damaged | All pages, one below the other |
| **Dragging** | Did nothing | Moves files to a folder, copies with `Ctrl`, and drops them in other programs |
| **Copy, cut and paste** | Inside RustyFiles only | Also to and from other programs, such as Dolphin |
| **Converting sound** | Not possible | To MP3, FLAC and WAV, from the right-click menu |
| **`Ctrl+Shift+1` to `6`** | Did nothing | Change the view, also with a Dutch keyboard |
| **Network shares without GVfs** | "volume doesn't implement mount" | The message says that GVfs has to be turned on, and how on NixOS |

Dragging to and pasting in other programs needs Wayland: see [what does not work yet](#what-does-not-work-yet).

<img alt="A sound file playing in the preview pane, next to pictures of a video and a PDF file" src="docs/nixos/images/preview.png" width="100%">

## Pictures

The same folder after the desktop was switched to light:

<img alt="RustyFiles in light mode, with a text file in the preview pane" src="docs/nixos/images/light.png" width="100%">

| Right-click menu | Two folders side by side |
|---|---|
| <img alt="The right-click menu of a sound file" src="docs/nixos/images/menu.png"> | <img alt="Dual pane with two folders" src="docs/nixos/images/dual-pane.png"> |
| **Grid with preview** | **Settings** |
| <img alt="Pictures in grid view, one of them in the preview pane" src="docs/nixos/images/grid.png"> | <img alt="Settings, Appearance" src="docs/nixos/images/settings.png"> |

All pictures were taken on DAW-OS in an emulator.

## Install

Try it, with [flakes](https://wiki.nixos.org/wiki/Flakes) turned on:

```sh
nix run github:SannyGrooves/NixOS-rustyfiles
```

The first start compiles the program. That takes about 16 minutes on four processor cores, and needs about 8 GB of memory.

Sound needs PipeWire, which NixOS desktops use. To install it on NixOS and open folders with it:

```nix
{
  inputs.nixpkgs.url = "github:NixOS/nixpkgs/nixos-26.11";
  inputs.rustyfiles.url = "github:SannyGrooves/NixOS-rustyfiles";

  outputs = { nixpkgs, rustyfiles, ... }: {
    nixosConfigurations.mypc = nixpkgs.lib.nixosSystem {
      system = "x86_64-linux";
      modules = [
        ./configuration.nix
        rustyfiles.nixosModules.default
        {
          programs.rustyfiles.enable = true;
          services.gvfs.enable = true; # Windows shares, WebDAV and NFS

          # The Windows Explorer look, with the icons of your desktop.
          environment.etc."xdg/rustyfiles/settings.toml".text = ''
            windows_file_explorer_theme = true
            icon_theme = "freedesktop"
            icon_theme_pack = "desktop"
            desktop_colors = true       # all colours of the KDE colour scheme
            run_in_background = false   # true: stays ready, with a tray icon
          '';
        }
      ];
    };
  };
}
```

The module makes RustyFiles the file manager: it opens folders, answers **Show in folder** of browsers and other programs, and on KDE Plasma takes `Meta+E` over from Dolphin. To install it beside your own file manager, add `programs.rustyfiles.defaultFileManager = false;`.

On DAW-OS there is nothing to install: choose it under **File manager** in the ISO DAW Builder.

**Systems:** built for NixOS 26.11 on `x86_64-linux`. It needs Rust 1.100, which the package takes from nixpkgs. On `aarch64-linux` the code passes the compiler's check, but nobody has built or run it there.

**The `v1` folder** is an earlier, separate package of the released upstream 1.3.3, without the changes above. It has a NixOS module, `programs.rustyfiles`. Its [README](v1/README.md) lists its limits.

```sh
nix run 'github:SannyGrooves/NixOS-rustyfiles?dir=v1'
```

## All features

✅ works on Linux · 🟡 works, with a limit · ❌ not on Linux yet

What was tried and what was only read in the code is written per feature in [docs/nixos/features.md](docs/nixos/features.md).

### Browse

| | Feature |
|---|---|
| ✅ | Tabs that you can reorder, pin, name and reopen; sessions with all tabs and panes |
| ✅ | Dual pane, with a comparison of both folders |
| ✅ | Views: details, list, cards, grid, photos and columns; grouping and sorting by several columns |
| ✅ | Sidebar with pinned folders, drives with free space, tags and the Recycle Bin |
| ✅ | Preview pane for pictures, text and code, which also plays sound and video; the Shelf to collect files from several folders |
| ✅ | Address bar that also takes commands; command palette (`F1`); history and quick jump |
| ✅ | Changes by other programs show at once |
| ✅ | Columns for the dimensions, camera, artist, album and more |
| ✅ | 49 languages, dark and light mode, colour themes, icon themes and your own font |

### Work with files

| | Feature |
|---|---|
| ✅ | Copy, move and delete with progress and a choice when names are the same |
| ✅ | Undo and redo; Recycle Bin with restore, shared with other Linux programs |
| ✅ | Rename many files at once |
| ✅ | Folder sizes, disk usage as a map, duplicate files, checksums |
| ✅ | Properties with owner and permissions |
| ✅ | Git state of files, when `git` is installed |
| ✅ | Archives open like folders: ZIP, 7z, RAR, tar and ISO. Create and change ZIP, 7z and tar |
| ✅ | Copy, cut and paste, also to and from other programs such as Dolphin (Wayland) |
| ✅ | Drag files to a folder, or to another program (Wayland; on X11 inside RustyFiles only) |
| ✅ | Convert pictures, documents, tables and archives; sound to MP3, FLAC, WAV and M4A; video to MP4, GIF, a picture or sound |
| ✅ | Rotate pictures |
| ✅ | Commands that KDE programs add to the right-click menu |
| ❌ | Rules that sort a folder by themselves: they can be written, but find no files on Linux yet |

### Open and find

| | Feature |
|---|---|
| ✅ | Open files with the default program or another one; open a terminal in the folder, also as administrator |
| ✅ | Be the default file manager, and answer "Show in folder" of other programs |
| ✅ | Search by name in a folder and everything below it, or on all drives at once with an index |
| ✅ | Quick search for files and programs, with `Meta+Space` from any program (KDE Plasma) |
| ✅ | DirectLook: `Space` shows a picture at full size, a PDF, text, code or the contents of an archive, and plays sound and video |
| 🟡 | Thumbnails, and PDF in the preview pane: pictures always; video, PDF and office files need a program that makes them. DAW-OS has them |
| ❌ | Camera RAW and office files in DirectLook |

### Drives and network

| | Feature |
|---|---|
| ✅ | Mount and eject drives and USB sticks |
| ✅ | SFTP and FTP servers. FTP sends files and passwords without encryption, so use it only in a network that you trust |
| ✅ | Ferry: send files to RustyFiles on other computers in your network, encrypted |
| 🟡 | Windows shares (SMB), WebDAV and NFS: need GVfs, which DAW-OS turns on. RustyFiles asks for the password |

### Desktop

| | Feature |
|---|---|
| ✅ | Windows Explorer look, with the icons, font and colours of your desktop; on KDE all colours of the scheme if you like |
| ✅ | Wayland and X11; graphics card or processor |
| ✅ | Notifications, and starting when you sign in |
| ✅ | Settings for every user, set by the system |
| ✅ | Tray icon, progress on the taskbar, sounds of the desktop |
| ❌ | Windows only: HyperGlass, the Dock, the Open and Save window of other programs, cloud drives |

## Useful keys

| Key | What it does | Key | What it does |
|---|---|---|---|
| `Ctrl+T`, `Ctrl+W` | New tab, close tab | `F2` | Rename |
| `Ctrl+Shift+T` | Reopen a closed tab | `Ctrl+Shift+N` | New folder |
| `Ctrl+Shift+D` | Dual pane | `Alt+P` | Preview pane |
| `Alt+Left`, `Alt+Right` | Back, forward | `Space` | DirectLook |
| `Ctrl+L` | Address bar | `Ctrl+F` | Search |
| `Ctrl+Z`, `Ctrl+Y` | Undo, redo | `F1` | All commands |
| `Ctrl+Shift+1` to `6` | Change the view | `Ctrl` while dragging | Copy instead of move |
| `Meta+Space` | Quick search, from any program | `Ctrl+Alt+Shift+T` | Light or dark |

On DAW-OS, `Meta+E` (the Windows key and E) opens RustyFiles.

## What does not work yet

- **On X11 and on GNOME, copied files stay inside RustyFiles.** Copy and paste with other programs needs a Wayland desktop with the data-control protocol, such as KDE Plasma. On X11 files can also not be dragged to other programs.
- **On GNOME, `Meta+Space` does not open quick search from other programs.** That key works on KDE Plasma only. The tray icon and progress on the dock were not tried on GNOME.
- **Dragging into a DAW was not tried**, only to folders and to Dolphin.
- **Rules that sort a folder** find no files on Linux.
- **Commands of KDE programs** show when they are plain menu files. Those that are plug-ins, such as Ark's, do not.
- **`Meta+Space` needs KDE Plasma.** With `run_in_background = false` it works while a RustyFiles window is open.
- **In DirectLook,** text in a PDF cannot be selected, and the file cannot be dragged out of the window.
- WebDAV, NFS and pictures of office files were not tried.
- It was tried in an emulator, not on real hardware.
- It does not update itself. A new version comes with your system.

The full list with the next steps is in [docs/nixos/todo.md](docs/nixos/todo.md).

## Documentation

| Page | About |
|---|---|
| [Architecture](docs/nixos/architecture.md) | How the parts fit together, with a diagram |
| [Development](docs/nixos/development.md) | Set up, build, test, and bring a new version to DAW-OS |
| [Features](docs/nixos/features.md) | Every feature on Linux, and how far it was checked |
| [Explorer look](docs/nixos/theme-gui.md) | Icons, fonts, colours and system defaults |
| [To do](docs/nixos/todo.md) | What is missing, most important first |
| [AGENTS.md](AGENTS.md), [CONTRIBUTING.md](CONTRIBUTING.md) | The rules for changes |

Build it from source:

```sh
git clone https://github.com/SannyGrooves/NixOS-rustyfiles
cd NixOS-rustyfiles
nix develop
cargo build --locked -p rf-app --bin rustyfiles
```

## Windows and macOS

This fork is about Linux. For Windows and macOS, use the releases of [the original project](https://github.com/gelenmedya/rustyfiles/releases/latest).

## Credits and licence

RustyFiles is made by Özer Güzel ([gelenmedya](https://github.com/gelenmedya/rustyfiles)) and contributors. MIT licence, see [LICENSE](LICENSE). Other people's work inside it is listed in [THIRD-PARTY-NOTICES.md](THIRD-PARTY-NOTICES.md).
