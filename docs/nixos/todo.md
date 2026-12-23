# To do: RustyFiles on NixOS

What does not work yet, and what to change. What works, and how far it was checked, is in [features.md](features.md).

DAW-OS builds this fork at a pinned commit. A fix reaches DAW-OS with a new pin: see [development.md](development.md#bring-a-new-version-to-daw-os).

## Not tried yet

- [ ] Dragging a sample into a DAW, also one that runs in Wine.
- [ ] WebDAV, NFS, a real NAS, and `smb://server` without a share name.
- [ ] Copy and paste with other programs on a desktop that is not KDE Plasma.
- [ ] Real hardware: everything was tried in an emulator.

## Missing parts of what works now

- [ ] **Copy and paste with other programs on X11 and GNOME.** `clipboard.rs` uses the Wayland data-control protocol, which they do not have. It needs `text/uri-list` in the clipboard of `rf-gpui`.
- [ ] **Drag files to other programs on X11.** `rf-gpui` starts such a drag on Wayland only.
- [ ] **Drag the file out of a DirectLook window** (`drag_out` in `rf-app/src/look/window.rs`), as the list does with `linux_drag.rs`.
- [ ] **Paste a copied picture or text as a new file** (`get_content` in `clipboard.rs`).
- [ ] **Convert sound to M4A.** It needs an AAC encoder.
- [ ] **Convert video.** It needs a decision first: ffmpeg would do it, as a new helper program.
- [ ] **Select text in a PDF in DirectLook** (`look_pdf.rs`).

## Later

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
