# To do for RustyFiles on Linux

Most important first. The state of each feature is in [features.md](features.md).

## 1. A default file manager needs these

- [ ] **Drag files.** Dragging from the list does nothing on Linux, not even to a folder in the same window.
  - Files: `crates/rf-app/src/ops.rs` (`start_drag_out`), `crates/rf-linux/src/stubs.rs` (`dnd`). `rf-gpui` can already start a file drag on Wayland (`start_external_drag`).
  - Done when: in the DAW-OS emulator a file dragged to a folder in the same window is moved, and one dragged to Dolphin is copied.
- [ ] **Copy and paste files with other programs.** RustyFiles keeps copied files to itself.
  - Files: `crates/rf-linux/src/platform.rs` (`clipboard`). `rf-gpui` has the clipboard code; it needs `text/uri-list` and KDE's mark for cut files.
  - Done when: a file copied in RustyFiles can be pasted in Dolphin and the other way round, and a cut file is moved.

- [ ] **`Ctrl+Shift+1` to `6` do not change the view.** Seen in the DAW-OS emulator; the View menu works. The likely cause, not confirmed: with Shift, Linux reports `!` or `@` instead of the number.
  - Files: `crates/rf-app/src/actions.rs`, the keyboard code of `rf-gpui` for Linux.
  - Done when: `Ctrl+Shift+2` shows the grid in the emulator, also with a Dutch keyboard.
- [ ] **`Ctrl+Alt+T` opens KDE's terminal**, not RustyFiles' dark or light switch. Use Settings, Appearance.

## 2. Good to have in DAW-OS

- [ ] **Thumbnails of video and PDF.** RustyFiles uses programs that bring a `.thumbnailer` file; KDE's do not.
  - Files: `nixdaw/modules/file-manager.nix` in DAW-OS.
  - Done when: an MP4 and a PDF show a picture in the emulator, and the extra size of the ISO is written down.
- [ ] **Play sound in the preview.** Useful for samples.
  - Files: `crates/rf-linux/src/stubs.rs` (`preview_host`), `crates/rf-player`.
  - Done when: Space on a WAV file plays it through PipeWire, and nothing uses the processor after the preview closes.
- [ ] **Preview of PDF.**
  - Files: `crates/rf-linux/src/platform.rs` (`look::pdf`).
  - Done when: the first page of a PDF shows in the preview pane.
- [ ] **All colours of a DAW-OS scheme.** Only the accent and dark or light are followed.
  - Files: `crates/rf-linux/src/platform.rs` (`accent`), `crates/rf-app/src/theme.rs`.
  - Done when: with a scheme such as Catppuccin, the window background is the scheme's.
- [ ] **Network places.** They need GVfs, which DAW-OS does not turn on.
  - Files: `nixdaw/modules/file-manager.nix`, `crates/rf-linux/src/gvfs.rs`.
  - Done when: `smb://` opens a guest share from the emulator, or the page tells the user why not.

## 3. Later

- [ ] **Tests of the interface on Linux.** `cargo test -p rf-app` does not compile here. Files: the tests in `crates/rf-app/src` that use `std::os::windows`, `gpui_platform_windows`, `FakeSource` or the Dock. Done when: `cargo test --locked -p rf-app` passes on Linux and on Windows.
- [ ] **Property columns** such as length and artist. Files: `crates/rf-linux/src/stubs.rs` (`propcols`). Done when: the Length column shows the right time for a WAV and an MP3.
- [ ] **Tray icon**, so that running in the background can be seen. Files: `stubs.rs` (`tray`). Done when: the icon shows in Plasma and Quit ends the process.
- [ ] **FTP.** Files: `stubs.rs` (`ftp`). Done when: a listing, a download and an upload work with a test server.
- [ ] **Right-click menu entries of KDE.** Files: `crates/rf-app/src/ctx_menu.rs`. Done when: a service menu from `share/kio/servicemenus` shows and runs.
- [ ] **ARM64.** Files: `nix/package.nix`. Done when: `nix build` passes on `aarch64-linux`.
- [ ] **Offer the Linux changes to upstream**, one per pull request. Done when: a fork update needs no hand-made merge in `crates/`.
