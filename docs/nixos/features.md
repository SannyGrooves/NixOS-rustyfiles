# What works on Linux

Read from the code of `crates/rf-linux` and `crates/rf-app` at upstream `1dd021a`, with the changes of this fork.

- **Works**: there is a real Linux version.
- **Partial**: works, with the limit that is named.
- **Stub**: the button or setting may show, but does nothing or says that it cannot.
- **Windows only**: left out here, or no sense outside Windows.

The last column says how far it was checked:

- **seen**: seen to work, on DAW-OS in an emulator or in a window on a virtual screen. Not on real hardware.
- **tests**: covered by `cargo test -p rf-linux -p rf-player -p rf-settings -p rf-ui` or `tools/test-linux.sh`, which pass.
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
| Extra property columns (dimensions, camera, artist, album...) | Works | `rf-app/src/folder_view/prop_cols.rs` | seen (dimensions, artist), tests |
| Commands of KDE programs (service menus) | Works, under "Show more options". A menu in the user's own folder must be executable, as in KDE. KDE's plug-ins, such as Ark's, cannot run | `servicemenu.rs` | seen, tests |
| Rules that sort a folder (organizer) | Stub: finds no files | `platform.rs` `organize` | code |
| Folder sizes, disk usage, duplicates, hashes | Works | `platform.rs` | code |
| Git state of files | Works, with `git` installed | `platform.rs` `git` | code |
| Changes by other programs show at once | Works | `inotify.rs` | seen |

## Open and find

| Feature | On Linux | Where | Checked |
|---|---|---|---|
| Open with the default program | Works, through `xdg-open` | `platform.rs` `shell` | code |
| Open with another program | Works, from the installed menu entries | `openwith.rs` | code |
| Open a terminal here | Works; as administrator with `sudo` in the terminal | `platform.rs` `shell` | seen (Konsole, and Ptyxis on GNOME) |
| Be the default file manager | Works, through `xdg-mime` | `stubs.rs` `default_fm` | seen, tests |
| "Show in folder" of other programs | Works (this fork) | `file_manager_service.rs` | seen |
| Search by name in a folder | Works, walks the folder each time | `search.rs` | tests |
| Index of all drives, instant search | Works. The index is compared with the disk at the start and when you search | `indexer.rs`, `nameindex.rs` | seen (from quick search), tests |
| Recently used files | Works, shared with other programs | `recent.rs` | tests |
| A global key for quick search | Works on KDE Plasma: `Meta+Space` | `rf-app/src/linux_desktop.rs` | seen |
| Choose a file or folder in Settings | Works, needs `zenity` or `kdialog` | `platform.rs` `dialogs` | code |
| Be the Open and Save window of other programs | Windows only | `rf-dialog` | code |

## Drives and network

| Feature | On Linux | Where | Checked |
|---|---|---|---|
| Drives with free space | Works | `devices.rs` | seen |
| Mount and eject | Works, through `udisksctl` | `devices.rs` | seen |
| SFTP | Works, own code. Copying from a server fetches the files first | `rf-win/src/sftp.rs`, `rf-app/src/shell_view.rs` | code |
| SMB, WebDAV, NFS | Partial: needs GVfs, which DAW-OS turns on. Asks for a password, and says so when GVfs is missing | `gvfs.rs` | seen (SMB, guest and with a password); WebDAV and NFS code |
| FTP | Works, without encryption: no FTPS | `ftp.rs` | seen (sign-in, list, copy both ways), tests |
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
| Convert sound to MP3, FLAC, WAV and M4A | Works; M4A through `ffmpeg` | `convert_audio.rs` | seen (WAV to MP3 and M4A), tests |
| Convert video | Works, through `ffmpeg`. The menu lists what your `ffmpeg` can make | `convert_video.rs` | seen (to HEVC and AV1), tests |
| Rotate pictures | Works; a JPEG keeps its quality | `platform.rs` `rotate` | seen (JPEG), tests |

## Look and desktop

| Feature | On Linux | Where | Checked |
|---|---|---|---|
| Windows Explorer look | Works (this fork) | [theme-gui.md](theme-gui.md) | seen |
| Desktop's icons, accent, font, dark or light | Works (this fork) | [theme-gui.md](theme-gui.md) | seen, tests |
| Defaults set by the system | Works (this fork) | `rf-settings/src/system_defaults.rs` | seen, tests |
| Wayland and X11 | Works; changes to X11 by itself if Wayland cannot draw | `rf-app/src/xwayland.rs` | seen |
| Notifications | Works, through `notify-send` | `platform.rs` `toast_post` | code |
| Tray icon, with a menu | Works, when RustyFiles keeps running in the background | `rf-app/src/linux_desktop.rs` | seen |
| All colours of the KDE colour scheme | Works, off by default ("The desktop's colours") | [theme-gui.md](theme-gui.md) | seen, tests |
| Keep running in the background | Works, with a tray icon. Off in DAW-OS | `rf-app/src/background.rs` | seen (off: ends within a second after the last window) |
| Start at sign-in | Works | `platform.rs` `dialogs` | code |
| Progress on the taskbar icon | Works on KDE Plasma and other docks that know Unity's signal | `rf-app/src/linux_desktop.rs` | seen |
| System sounds | Works, from the installed sound theme, through `pw-play` | `sound.rs` | tests; the sound file itself was heard, not from RustyFiles |
| Updates | None: a new version comes with the system | `rf-app/src/linux_stubs.rs` | code |
| Share sheet, compatibility mode, signatures, cloud drives' own columns | Windows only | `stubs.rs` | code |
| Dock, desktop, HyperGlass, shell replacement | Windows only | `rf-app/src/linux_stubs.rs` | code |
