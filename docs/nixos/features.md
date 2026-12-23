# What works on Linux

Read from the code of `crates/rf-linux` and `crates/rf-app` at upstream `1dd021a`, with the changes of this fork.

- **Works**: there is a real Linux version.
- **Partial**: works, with the limit that is named.
- **Stub**: the button or setting may show, but does nothing or says that it cannot.
- **Windows only**: left out here, or no sense outside Windows.

The last column says how far it was checked:

- **seen**: seen to work, on DAW-OS in an emulator or in a window on a virtual screen. Not on real hardware.
- **tests**: covered by `cargo test -p rf-linux -p rf-player -p rf-settings -p rf-ui`, which pass.
- **code**: only read. Not verified.

## Files and folders

| Feature | On Linux | Where | Checked |
|---|---|---|---|
| Open folders, tabs, dual pane, sessions | Works | shared, `platform.rs` `listing` | seen (tabs, dual pane); sessions code |
| Copy, move, delete, with progress and conflicts | Works | `ops.rs` | seen (copy), tests |
| Rename, new folder, undo | Works | `platform.rs` `fileops` | seen (rename, undo); new folder code |
| Trash: move, list, restore, empty | Works, on every drive | `platform.rs` `recycle` | seen (move, list, undo), tests |
| Copy and paste inside RustyFiles | Works | `clipboard.rs` | seen, tests |
| Copy, cut and paste files to or from other programs | Works on Wayland with the data-control protocol (KDE Plasma). On X11 and GNOME files stay inside RustyFiles | `clipboard.rs` | seen (both ways with Dolphin), tests |
| Drag files from the list, to a folder or another program | Works. To another program on Wayland only. `Ctrl` copies | `rf-app/src/linux_drag.rs` | seen (to a folder, with `Ctrl`, to Dolphin); to a tab code |
| Drag files from Home and from quick search | Works | `rf-app/src/linux_drag.rs` | code |
| Drag the file out of DirectLook | Stub | `stubs.rs` `dnd::drag_out` | code |
| Drag files in from another program | Works: `rf-gpui` takes file drops on Wayland and X11 | `rf-gpui` | code |
| Links | Works: symbolic links | `stubs.rs` `shortcut` | code |
| Properties, owner and permissions | Works: shown as on Linux | `stubs.rs` `security` | code |
| Extra property columns (camera, length, artist) | Stub | `stubs.rs` `propcols` | code |
| Folder sizes, disk usage, duplicates, hashes | Works | `platform.rs` | code |
| Git state of files | Works, with `git` installed | `platform.rs` `git` | code |
| Changes by other programs show at once | Works | `inotify.rs` | seen |

## Open and find

| Feature | On Linux | Where | Checked |
|---|---|---|---|
| Open with the default program | Works, through `xdg-open` | `platform.rs` `shell` | code |
| Open with another program | Works, from the installed menu entries | `openwith.rs` | code |
| Open a terminal here | Works; as administrator: stub | `platform.rs` `shell` | code |
| Be the default file manager | Works, through `xdg-mime` | `stubs.rs` `default_fm` | seen, tests |
| "Show in folder" of other programs | Works (this fork) | `file_manager_service.rs` | seen |
| Search by name in a folder | Works, walks the folder each time | `search.rs` | tests |
| Index of all drives, instant search | Stub | `stubs.rs` `indexer` | code |
| Recently used files | Works, shared with other programs | `recent.rs` | tests |
| A global key for quick search | Stub | `stubs.rs` `hotkey` | code |
| Choose a file or folder in Settings | Works, needs `zenity` or `kdialog` | `platform.rs` `dialogs` | code |
| Be the Open and Save window of other programs | Windows only | `rf-dialog` | code |

## Drives and network

| Feature | On Linux | Where | Checked |
|---|---|---|---|
| Drives with free space | Works | `devices.rs` | seen |
| Mount and eject | Works, through `udisksctl` | `devices.rs` | seen |
| SFTP | Works, own code | `rf-win/src/sftp.rs` | code |
| SMB, WebDAV, NFS | Partial: needs GVfs, which DAW-OS turns on. Asks for a password, and says so when GVfs is missing | `gvfs.rs` | seen (SMB, guest and with a password); WebDAV and NFS code |
| FTP | Stub | `stubs.rs` `ftp` | code |
| Ferry: send files to devices nearby | Works, asks the firewall for open ports | `rf-nearby` | code |

## Look at and change files

| Feature | On Linux | Where | Checked |
|---|---|---|---|
| Thumbnails of pictures | Works, cache shared with other programs | `thumbnails.rs` | seen, tests |
| Thumbnails of video, PDF and office files | Partial: needs a program that brings a `.thumbnailer` file. KDE's own thumbnailers do not count. DAW-OS has them | `thumbnails.rs` | seen (MP4, PDF, PDF in the preview pane); office files code |
| Preview of pictures, text and code | Works | `rf-app/src/preview.rs` | seen (picture, text) |
| DirectLook (`Space`): pictures | Works, at full size and turned as the camera says | `look_decode.rs` | seen, tests |
| DirectLook: PDF | Works, through `pdfinfo` and `pdftoppm`. Text cannot be selected | `look_pdf.rs` | seen, tests |
| DirectLook: sound and video | Works, sound through PipeWire (`pw-cat`) | `rf-player/src/pipe_sink.rs` | seen (WAV), tests |
| Playing sound and video in the preview pane | Works. Uses no processor time after it closes | `preview_media.rs`, `rf-app/src/linux_video.rs` | seen (WAV, MP4), tests |
| Preview of office files and camera RAW | Stub | `platform.rs` `look` | code |
| Archives: ZIP, 7z, RAR, tar, ISO | Works | `rf-archive` | code |
| Convert pictures, documents, tables | Works | `stubs.rs` `convert`, `convert_documents.rs` | code |
| Convert sound to MP3, FLAC and WAV | Works; not to M4A | `convert_audio.rs` | seen (WAV to MP3), tests |
| Convert video | Stub | `stubs.rs` `convert_video` | code |
| Rotate pictures | Stub | `platform.rs` `rotate` | code |

## Look and desktop

| Feature | On Linux | Where | Checked |
|---|---|---|---|
| Windows Explorer look | Works (this fork) | [theme-gui.md](theme-gui.md) | seen |
| Desktop's icons, accent, font, dark or light | Works (this fork) | [theme-gui.md](theme-gui.md) | seen, tests |
| Defaults set by the system | Works (this fork) | `rf-settings/src/system_defaults.rs` | seen, tests |
| Wayland and X11 | Works; changes to X11 by itself if Wayland cannot draw | `rf-app/src/xwayland.rs` | seen |
| Notifications | Works, through `notify-send` | `platform.rs` `toast_post` | code |
| Tray icon | Stub | `stubs.rs` `tray` | code |
| Keep running in the background | Partial: works, but without a tray icon nothing shows it. Off in DAW-OS | `rf-app/src/background.rs` | seen (off: ends within a second after the last window) |
| Start at sign-in | Works | `platform.rs` `dialogs` | code |
| Progress on the taskbar icon | Stub | `stubs.rs` `taskbar_progress` | code |
| System sounds | Stub | `stubs.rs` `sound` | code |
| Updates | None: a new version comes with the system | `rf-app/src/linux_stubs.rs` | code |
| Share sheet, compatibility mode, signatures, cloud drives' own columns | Windows only | `stubs.rs` | code |
| Dock, desktop, HyperGlass, shell replacement | Windows only | `rf-app/src/linux_stubs.rs` | code |
