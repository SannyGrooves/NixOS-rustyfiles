# rustyfiles on NixOS (v1)

A Nix flake that builds [rustyfiles](https://github.com/gelenmedya/rustyfiles) **1.3.3** (MIT) on NixOS, and a
NixOS module that makes it the file manager. It comes from [Nix-DAW-OS](https://github.com/SannyGrooves/Nix-DAW-OS).

It builds the released 1.3.3 from upstream, not the source in the rest of this repository.

## Try it

```sh
nix run 'github:SannyGrooves/NixOS-rustyfiles?dir=v1'
```

The first build compiles rustyfiles, which takes a while (about half an hour on two processor cores).

## Use it on NixOS

```nix
{
  inputs.rustyfiles.url = "github:SannyGrooves/NixOS-rustyfiles?dir=v1";

  outputs = { nixpkgs, rustyfiles, ... }: {
    nixosConfigurations.mypc = nixpkgs.lib.nixosSystem {
      system = "x86_64-linux";
      modules = [
        ./configuration.nix
        rustyfiles.nixosModules.default
        { programs.rustyfiles.enable = true; }
      ];
    };
  };
}
```

`programs.rustyfiles.defaultFileManager` (on by default) makes it open folders and **Show in folder**, and on
KDE Plasma takes `Meta+E` from Dolphin. Turn it off to only install the program.

## What is here

| File | Holds |
| --- | --- |
| `package.nix` | How rustyfiles is built |
| `module.nix` | `programs.rustyfiles` |
| `filemanager1.py`, `bridge.nix` | **Show in folder** (`org.freedesktop.FileManager1`), which rustyfiles does not answer on Linux |
| `test_filemanager1.py` | Its tests, run when it is built |
| `com.rustyfiles.linux.desktop` | The menu entry |

## Limits

- Upstream calls the Linux version experimental.
- **It cannot drag files.** Use Dolphin, or the other program's own file browser.
- It does not update itself.
- Network shares inside rustyfiles need GVfs.
- Dolphin is installed along with it, for places rustyfiles cannot show (`trash:/`, `smb://`).
- Made for KDE Plasma and `x86_64-linux`. Tried in an emulator inside DAW-OS, **not on real hardware**.
- Some of those emulator boots ended on a black screen or a broken desktop. The cause is not known.
