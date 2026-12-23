# The Windows Explorer look on Linux

The setting is **Windows File Explorer look**, in Settings, Appearance. Upstream describes what it changes in [windows-file-explorer-theme.md](../design/windows-file-explorer-theme.md). On Windows it draws with Microsoft's own icons and fonts, which cannot be used or shared elsewhere. This page is about what takes their place on Linux.

## What it looks like and where it comes from

| Part | Windows | Linux |
|---|---|---|
| Bars, spacing, menus | same code | same code |
| Toolbar and menu glyphs | Segoe Fluent Icons | 24 pictures of [Fluent UI System Icons](https://github.com/microsoft/fluentui-system-icons), which Microsoft shares under the MIT licence |
| File and folder icons | from Windows | from the icon theme of the desktop |
| Font | Segoe UI, when Explorer's measures are on | the font of the desktop |
| Dark or light, accent colour | from Windows | from the desktop |

No font, icon or logo of Windows is in this repository.

## Icons

Two settings decide which file and folder icons show:

```toml
icon_theme = "freedesktop"
icon_theme_pack = "desktop"
```

`"desktop"` means: whatever icon theme the desktop uses now. In Settings it is called "The desktop's icon theme". In DAW-OS that is the glass set, the dark set, or your own `.zip`. The program looks in `~/.icons` and in `icons` below every folder of `XDG_DATA_DIRS`. A type without its own picture gets the picture of its kind, then a plain page. If the theme has nothing at all, the built-in icon stays.

The toolbar glyphs are in `crates/rf-ui/assets/icons-explorer/`. The list in `crates/rf-ui/src/explorer_icons.rs` connects each one to the character that the Windows font uses for the same button. To add one:

1. Take the 20 px "regular" SVG from `@fluentui/svg-icons`.
2. Put it in that folder, and add a line to the list.
3. If the button is drawn only `cfg(windows)`, widen that to `any(windows, target_os = "linux")`.

## Colours and font

The first answer counts:

| | KDE | Otherwise |
|---|---|---|
| Accent | `AccentColor` in `kdeglobals` | pywal, GNOME, a built-in blue |
| Dark or light | window colour in `kdeglobals`, or in the colour scheme named there | pywal, GNOME, `GTK_THEME`, dark |
| Icon theme | `Theme` under `[Icons]` | GNOME, `hicolor` |
| Font | `font` under `[General]` | the font the system calls `system-ui` |

`kdeglobals` is read from `~/.config` first, then from the folders of `XDG_CONFIG_DIRS`. This is how the DAW-OS defaults in `/etc/xdg` are seen before a user has chosen anything. A font that is not installed is skipped. Colours chosen inside RustyFiles win over the desktop.

With "The desktop's colours" on (`desktop_colors = true`; Settings, Appearance, Theme and colours), the backgrounds and text also come from the KDE colour scheme: the window from `[Colors:Window]`, the file list from `[Colors:View]`. It works while the theme is "Use system setting", and a change shows at once. It is off by default, and on in DAW-OS.

## System defaults

A distribution can set defaults for every user in `/etc/xdg/rustyfiles/settings.toml` (or `rustyfiles/settings.toml` in any folder of `XDG_CONFIG_DIRS`; the first folder wins). The file has the form of the user's own `~/.config/rustyfiles/settings.toml` and may name any setting.

- The program only reads it.
- A value in the user's own file always wins.
- A save writes only what the user changed. A later change in the system's file still reaches every setting that the user left alone.
- "Reset" goes back to the system's value.
- A file with a mistake is skipped, with a line in the log.
- One limit: a user file from before the system had defaults already holds every setting, so for that user nothing changes.

DAW-OS sets:

```toml
windows_file_explorer_theme = true
icon_theme = "freedesktop"
icon_theme_pack = "desktop"
desktop_colors = true
run_in_background = false
```

The code is `crates/rf-settings/src/system_defaults.rs`.

## Differences from Windows

- The look was checked in a window on a virtual screen: dark and light, another accent, the glass icons, Inter, the menus, Settings and the Recycle Bin. Not checked: other colour schemes and screens with a scale above 100%.
- Mica and other glass effects of Windows are not there. The window can be translucent if the desktop supports it.
- Drives, Home and the Recycle Bin have icons of the desktop, not the pictures of Windows. The tab of the Recycle Bin has a built-in icon.
- The right-click menu has RustyFiles' own commands, and the service menus of KDE under "Show more options".
