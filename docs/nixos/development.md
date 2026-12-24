# Work on RustyFiles for NixOS

Read [AGENTS.md](../../AGENTS.md) first: small changes, never `cargo fmt`, and Windows and macOS must keep building. How the parts fit together is in [architecture.md](architecture.md).

## Set up

You need Nix with flakes, and about 15 GB of free disk space. On Windows, work in WSL and keep the clone in your Linux home folder; under `/mnt/c` a build is much slower.

```sh
git clone https://github.com/SannyGrooves/NixOS-rustyfiles
cd NixOS-rustyfiles
nix develop
```

`nix develop` gives Rust 1.100, the libraries, the helper programs and `rust-analyzer`. Clippy is left out: nixpkgs has no ready-made build of it for this Rust version.

## Build and try

```sh
cargo build --locked -p rf-app --bin rustyfiles

mkdir -p /tmp/rf-test
RUSTYFILES_CONFIG_DIR=/tmp/rf-test RUSTYFILES_MULTI_INSTANCE=1 target/debug/rustyfiles ~
```

Those two variables keep your own settings and your running RustyFiles out of the test. With little memory, build with `CARGO_BUILD_JOBS=3`.

To see what DAW-OS shows, make a folder with the DAW-OS defaults and put it first in `XDG_CONFIG_DIRS`:

```sh
mkdir -p /tmp/rf-xdg/rustyfiles
cat > /tmp/rf-xdg/rustyfiles/settings.toml <<'EOF'
windows_file_explorer_theme = true
icon_theme = "freedesktop"
icon_theme_pack = "desktop"
run_in_background = false
desktop_colors = true
EOF
XDG_CONFIG_DIRS=/tmp/rf-xdg:/etc/xdg RUSTYFILES_CONFIG_DIR=/tmp/rf-test RUSTYFILES_MULTI_INSTANCE=1 target/debug/rustyfiles ~
```

## Test

```sh
cargo test --locked -p rf-linux -p rf-player
cargo test --locked -p rf-settings -p rf-ui
nix build
result/bin/rustyfiles ~
```

The tests of the interface (`rf-app`) run with `tools/test-linux.sh`. It leaves out the 91 tests in `tools/test-linux-skip.txt`, which only Windows can pass: most use paths such as `C:\Users`. Read that list again after a merge from upstream.

`nix build` does not run the tests, because the tests of the Linux layer need a home folder and a real `/proc`.

Nix sees only files that Git knows: run `git add` for a new file before `nix build`.

## When Cargo.lock changes

1. In `nix/package.nix`, set `cargoHash = lib.fakeHash;`.
2. Run `nix build`. It stops and prints the right hash after `got:`.
3. Put that hash in `cargoHash` and build again.

Never copy a hash from another version. A new Git dependency is covered by the same single hash.

## Take changes from upstream

```sh
git fetch https://github.com/gelenmedya/rustyfiles main
git merge FETCH_HEAD
cargo build --locked -p rf-app --bin rustyfiles
```

If the build misses a function in `rf_win`, upstream added it for Windows only. Add it to `crates/rf-linux`, with a real version if Linux can do it and an empty one in `stubs.rs` if not. Upstream's `rust-toolchain.toml` in `rf-gpui` decides the Rust version; when it changes, change `rustPackages_1_100` in `nix/package.nix`.

## Bring a new version to DAW-OS

DAW-OS pins one commit of this fork. The commit has to be on GitHub.

1. Try the local fork first, in `nixdaw/` of DAW-OS:

   ```sh
   nix build .#nixosConfigurations.iso.config.system.build.toplevel \
     --override-input rustyfiles path:/path/to/NixOS-rustyfiles
   ```

   `path:` copies the whole folder, `target/` too. Use a clean clone, or build with `CARGO_TARGET_DIR` outside it.
2. Push the commit.
3. In `nixdaw/flake.nix`, put its full commit ID in `inputs.rustyfiles.url`.
4. Run `nix flake update rustyfiles`. Only the `rustyfiles` entry of `flake.lock` may change.
5. Run `scripts/check-systems.sh` and `scripts/test-iso.sh`.

## Another Linux distribution or desktop

- **Other NixOS systems:** use `nixosModules.default` of this flake (`nix/module.nix`) or `packages.<system>.rustyfiles`, or call `nix/package.nix` with a nixpkgs that has `rustPackages_1_100`.
- **Other distributions:** the program needs `libxkbcommon`, `libwayland-client`, `libGL` and `libvulkan` when it starts, and uses `gio`, `gsettings`, `gdbus`, `notify-send`, `ffmpeg`, `pw-play`, `udisksctl`, `xdg-mime` and `xdg-open` when they are there. Install the menu entry as `com.rustyfiles.linux.desktop`; the program looks for that name.
- **Other desktops:** colours, icons and font come from KDE's `kdeglobals`, then from GNOME's settings, which are read again when `~/.config/dconf` changes. A desktop with neither gets the program's own look. The code is `accent` in `crates/rf-linux/src/platform.rs`.
- **ARM64:** `cargo check --target aarch64-unknown-linux-gnu` passes (24 December 2026). Nobody has built the package or run it there yet.
