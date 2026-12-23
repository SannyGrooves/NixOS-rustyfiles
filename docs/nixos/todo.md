# To do: RustyFiles on NixOS

What does not work, why, and what to change. Checked against `main` (`e7cf750f`) and its README.

- **Seen**: tried in a window on a virtual screen, with the 1.3.3 build that DAW-OS ships. The fork's 1.3.4-beta.2 was not built.
- **Code**: only read in the fork's source.

**Where a fix lands.** DAW-OS builds upstream 1.3.3 (`nixdaw/pkgs/rustyfiles`), not this fork. Section 1 works there as it is. Code changes (sections 2 and 3) reach DAW-OS only when it builds the fork or carries a patch.

## 1. Settings only, no code

Save this as `nixdaw/modules/file-manager-extras.nix` and import it next to the other modules. It also works in any NixOS configuration.

```nix
{ pkgs, ... }:
let
  pdfThumb = pkgs.writeShellScript "pdf-thumb" ''
    # $1 size, $2 input, $3 output: pdftoppm adds .png to the name itself
    exec ${pkgs.poppler-utils}/bin/pdftoppm -f 1 -singlefile -png -scale-to "$1" "$2" "''${3%.png}"
  '';
  pdfThumbnailer = pkgs.writeTextDir "share/thumbnailers/pdf.thumbnailer" ''
    [Thumbnailer Entry]
    Exec=${pdfThumb} %s %i %o
    MimeType=application/pdf;
  '';
in
{
  services.gvfs.enable = true; # Samba, WebDAV, NFS
  environment.systemPackages = [
    pkgs.ffmpegthumbnailer # video
    pkgs.libgsf # office files that carry their own preview picture
    pdfThumbnailer
  ];
}
```

The package set of DAW-OS builds with this added. The ISO was not built or booted with it.

- [ ] **Samba (`smb://`).** *Seen.*
  - Why: DAW-OS does not turn on GVfs. The only message is "volume doesn't implement mount".
  - Adds: about 30 MiB (`services.gvfs.enable`).
  - Tried: with GVfs running, a guest share on a test Samba server opened from the address bar and was listed under **Network**.
  - Not tried: a share with a password, WebDAV, NFS, a real NAS, `smb://server` without a share name.
  - Done when: `smb://server/share` opens on DAW-OS.
- [ ] **Thumbnails of video and PDF, and PDF page 1 in the preview pane.** *Seen.*
  - Why: the built DAW-OS system has no `.thumbnailer` file at all.
  - Adds: video under 1 MiB, office 1 MiB, PDF 7 MiB.
  - Tried: with the video and PDF thumbnailers given to the program outside a NixOS system, pictures appeared in the list and page 1 in the pane. Office files were not tried.
  - Done when: an MP4 and a PDF show a picture, and `Alt+P` on the PDF shows page 1.
- [ ] **`Ctrl+Shift+1` to `6`, until the code is fixed.** *Seen, all six.*
  - Close RustyFiles and add this to `~/.config/rustyfiles/settings.toml`. If the file has a `[keybindings]` section already, add the lines there.

```toml
[keybindings]
"ctrl-!" = "ViewDetails"
"ctrl-@" = "ViewGrid"
"ctrl-#" = "ViewColumns"
"ctrl-$" = "ViewCards"
"ctrl-%" = "ViewList"
"ctrl-^" = "ViewPhotos"
```

## 2. Small code changes, one pull request each

In order of use on a DAW system.

- [ ] **No sound in DirectLook.** *Seen.* `Space` on a WAV opens a player and on an MP4 plays the video, both silent.
  - Why: there is no Linux sound output. The log says "WASAPI audio output is Windows-only".
  - Change: give `wasapi_sink()` in `crates/rf-player/src/audio_out.rs` a Linux version (an `AudioSink`). Either the `cpal` crate (a new dependency: `AGENTS.md` says to ask first) or a pipe to `pw-cat`.
  - Done when: `Space` on a WAV is heard through PipeWire, and stops when the window closes.
- [ ] **Pictures in DirectLook are small.** *Seen.* Only a 256 px version shows.
  - Why: the log says "image decode not implemented on Linux yet".
  - Change: write `dimensions`, `decode_full` and `decode_picture` in `crates/rf-linux/src/platform.rs` (`look::decode`) with the `image` crate, as `open_oriented` in `thumbnails.rs` does.
  - Done when: `Space` on a large photo shows it at full size, turned as its EXIF says. Camera RAW stays unsupported.
- [ ] **DirectLook calls a healthy PDF damaged.** *Seen.* "This file can't be read as a PDF; it may be damaged."
  - Why: `look::pdf::Pdf::open` always fails, and `rf-app/src/look/viewers/pdf.rs` reads that failure as damage.
  - Change: build `Pdf` on `pdfinfo` and `pdftoppm`, and add `poppler-utils` to `helpers` in `nix/package.nix`.
  - Done when: `Space` on a PDF pages through it.
- [ ] **`Ctrl+Shift+1` to `6` do nothing.** *Seen, cause confirmed.*
  - Why: `Shift+1` arrives as `ctrl-!`, and `keys::shifted_char` in `crates/rf-linux/src/stubs.rs` returns nothing, so no key is bound to that form.
  - Change: write `shifted_char` for Linux, or bind the six shifted forms in `bind_layout_shifted` (`crates/rf-app/src/actions.rs`).
  - Done when: `Ctrl+Shift+2` shows the grid, also with a Dutch layout.
- [ ] **The message does not say that GVfs is missing.** *Seen.*
  - Why: `gvfs.rs` only recognizes a missing `gio` command, and the package always brings one.
  - Change: in `why_not`, turn "implement mount" into a message about GVfs. Run `gio` with `LC_ALL=C.UTF-8` in `run_gio`, so that the text it matches is not translated.
  - Done when: without GVfs the dialog says that GVfs is not turned on.

## 3. Larger code work

- [ ] **Drag files.** *Code.* Dragging from the list does nothing.
  - Why: every drag goes through `dnd::drag_out` in `stubs.rs`, which is empty.
  - Change: `rf-gpui` can already do this on Wayland, so it should not need a change: give the rows `on_drag`, handle the drop with `on_drop` inside the window, and return the files from `external_drag_payload` for other programs. Read in the `rf-gpui` of 1.3.3; check the fork's newer one. Replaces the Linux path of `start_drag_out` (`ops.rs`) and of `start_drag` (`quick_search.rs`). X11 needs its own code.
  - Done when: a file dragged to a folder is moved, and one dragged to Dolphin is copied.
- [ ] **Copy and paste files with other programs.** *Code.*
  - Change: the clipboard of `rf-gpui` holds text and pictures only. It needs `text/uri-list` and KDE's mark for cut files, then `clipboard` in `platform.rs` can use it.
  - Done when: copy and cut work both ways between RustyFiles and Dolphin.
- [ ] **Sound and video in the preview pane.** *Code.* Do the DirectLook sound first.
  - Change: `preview_host` in `stubs.rs` is empty, and `owner()` in `crates/rf-app/src/preview.rs` accepts a Windows window only, so a player alone would not make Play work.
  - Done when: Play in the pane is heard, and nothing uses the processor after the pane closes.
- [ ] **Convert sound.** *Code.*
  - Change: `rf-convert` writes WAV and FLAC and has its own MP3 encoder. Port `rf-win/src/convert_audio.rs` without Media Foundation to `convert_audio` in `stubs.rs`. M4A needs another encoder. Video conversion needs a decision first (ffmpeg).
  - Done when: a WAV converts to FLAC and to MP3 in RustyFiles.

## 4. Later

- [ ] A NixOS module in the root flake, so that a plain install also takes "Show in folder" and `Meta+E` from Dolphin. `v1/module.nix` does this.
- [ ] Tray icon (`tray`), progress on the taskbar (`taskbar_progress`), system sounds (`sound`), all in `stubs.rs`.
- [ ] Columns for length, artist and camera (`propcols`).
- [ ] Rotate pictures (`rotate` in `platform.rs`).
- [ ] Index of all drives (`indexer`) and a global quick-search key (`hotkey`).
- [ ] FTP (`ftp` in `stubs.rs`).
- [ ] KDE service menus in the right-click menu (`ctx_menu.rs`).
- [ ] All colours of a DAW-OS scheme (`accent` in `platform.rs`, `rf-app/src/theme.rs`).
- [ ] Open a terminal as administrator.
- [ ] `Ctrl+Alt+T` opens KDE's terminal instead of switching light and dark: pick another key.
- [ ] `cargo test -p rf-app` on Linux, an ARM64 build, a test on real hardware, and offering the Linux changes to upstream.

Not planned, Windows only: HyperGlass, the Dock, shell replacement, the Open and Save window, cloud drives. No self-update on purpose: a new version comes with the system.

## README lines to correct

`README.md` and `docs/nixos/features.md` say otherwise on these points:

- [ ] "DirectLook: `Space` shows a picture": only a small one, and PDF fails (*seen*).
- [ ] "Playing sound and video" is marked as missing: DirectLook plays video and runs the audio player, without sound (*seen*). The preview pane does not play.
- [ ] SMB "needs a saved login or guest": RustyFiles also has a password prompt (*code*).
