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
- [ ] **Select text in a PDF in DirectLook** (`look_pdf.rs`).

## Later

- [ ] **Rules that sort a folder** (`organize` in `platform.rs` finds and moves nothing). Before it may move files, `ProtectedPaths::from_env` in `rf-core/src/organize/safety.rs` has to know the system folders of Linux.
- [ ] A global quick-search key on desktops other than KDE Plasma, through the GlobalShortcuts portal.
- [ ] FTPS: FTP with encryption.
- [ ] Service menus that are KDE plug-ins.
- [ ] Larger previews of `.cdr` and `.eps` files in DirectLook, and camera RAW.
- [ ] A test on real hardware, and running the program on ARM64.
- [ ] Offer the Linux changes to upstream.

Not planned, Windows only: HyperGlass, the Dock, shell replacement, the Open and Save window, cloud drives. No self-update on purpose: a new version comes with the system.
