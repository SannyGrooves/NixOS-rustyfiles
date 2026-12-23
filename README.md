# RustyFiles for NixOS

[RustyFiles](https://github.com/gelenmedya/rustyfiles) is a file manager written in Rust, by Özer Güzel (gelenmedya).
This fork packages it as a Nix flake and adapts it to Linux desktops, for use on NixOS and in
[DAW-OS](https://github.com/SannyGrooves/Nix-DAW-OS).

**This is an unofficial fork.** The author of RustyFiles does not make or support it. For Windows and macOS, get
RustyFiles from [upstream](https://github.com/gelenmedya/rustyfiles/releases). Upstream calls its Linux version
experimental.

## Try it

You need Nix with flakes turned on.

```sh
nix run github:SannyGrooves/NixOS-rustyfiles
```

The first run compiles RustyFiles from source, which takes a while.

## Install on NixOS

```nix
{
  inputs.nixpkgs.url = "github:NixOS/nixpkgs/nixos-26.11";
  inputs.rustyfiles.url = "github:SannyGrooves/NixOS-rustyfiles";

  outputs = { nixpkgs, rustyfiles, ... }: {
    nixosConfigurations.mypc = nixpkgs.lib.nixosSystem {
      system = "x86_64-linux";
      modules = [
        ./configuration.nix
        ({ pkgs, ... }: {
          environment.systemPackages = [
            rustyfiles.packages.${pkgs.stdenv.hostPlatform.system}.default
          ];
          # Open folders with RustyFiles.
          xdg.mime.defaultApplications."inode/directory" = "com.rustyfiles.linux.desktop";
        })
      ];
    };
  };
}
```

The package also brings a service for **Show in folder** in browsers and other programs. On KDE Plasma, Dolphin
claims the same name, so Dolphin may still answer, and `Meta+E` stays with Dolphin.
[`v1/module.nix`](v1/module.nix) shows one way to take both over.

### Settings for every user

A system can set defaults that each user can still change. These turn on the Windows Explorer look with the
desktop's own icons:

```nix
environment.etc."xdg/rustyfiles/settings.toml".text = ''
  windows_file_explorer_theme = true
  icon_theme = "freedesktop"
  icon_theme_pack = "desktop"
  run_in_background = false
'';
```

## What this fork adds

- A Nix package, a flake and a development shell.
- The **Windows Explorer look** on Linux, with Microsoft's MIT-licensed Fluent icons in the toolbar.
- Icons, accent colour, font and dark or light mode taken from the desktop.
- System-wide default settings.
- **Show in folder** from other programs.
- Emptying the Recycle Bin works again.

More in [the Explorer look](docs/nixos/theme-gui.md).

## What works on Linux

| Works | Does not work yet |
| --- | --- |
| Tabs, dual pane, sessions | **Dragging files** out of the list, even to a folder in the same window |
| Copy, move, delete, rename, trash | **Copy and paste of files** to or from other programs |
| Archives: ZIP, 7z, RAR, tar, ISO | Preview of PDF, office files, video and audio |
| Search by name in a folder | Instant search over all drives |
| Drives, mount and eject, SFTP | FTP, tray icon |
| Picture thumbnails, previews of pictures, text and code | Updates from inside the program |

Some of this was checked only by reading the code. [features.md](docs/nixos/features.md) lists every feature and how
far it was checked. Network places (SMB, WebDAV, NFS) need GVfs.

## Systems

- Built for NixOS 26.11. It needs Rust 1.100, which the package takes from nixpkgs.
- `x86_64-linux`. The flake also lists `aarch64-linux`, which nobody has built yet.
- So far it has run only on virtual screens and in an emulator, not on real hardware.

## The `v1` folder

[`v1/`](v1/) is an earlier, separate package of the **released upstream 1.3.3**, without the changes above. It has a
NixOS module, `programs.rustyfiles`, and was boot-tested inside DAW-OS in an emulator. Its
[README](v1/README.md) lists its limits.

```sh
nix run 'github:SannyGrooves/NixOS-rustyfiles?dir=v1'
```

## Work on it

```sh
git clone https://github.com/SannyGrooves/NixOS-rustyfiles
cd NixOS-rustyfiles
nix develop
cargo build --locked -p rf-app --bin rustyfiles
```

- [Development](docs/nixos/development.md): building, testing, taking changes from upstream
- [Architecture](docs/nixos/architecture.md): how the parts fit together
- [To do](docs/nixos/todo.md): what is missing, most important first
- [AGENTS.md](AGENTS.md) and [CONTRIBUTING.md](CONTRIBUTING.md): the rules for changes

Please do not report problems of the NixOS version upstream.

## Licence

MIT, © 2026 Özer Güzel (gelenmedya): see [LICENSE](LICENSE). Licences of the libraries and icons used are in
[THIRD-PARTY-NOTICES.md](THIRD-PARTY-NOTICES.md).
