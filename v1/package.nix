# rustyfiles (https://github.com/gelenmedya/rustyfiles, MIT) for NixOS.
# Built from a released tag. Upstream calls its Linux build experimental.
# To move to a newer release: change version and rev, set both hashes to lib.fakeHash, and put in
# the ones Nix then names.
{
  lib,
  rustPlatform,
  fetchFromGitHub,
  pkg-config,
  patchelf,
  makeWrapper,
  fontconfig,
  freetype,
  libglvnd,
  libxkbcommon,
  vulkan-loader,
  wayland,
  libx11,
  libxcb,
  libxcursor,
  libxi,
  zstd,
  xdg-utils,
  glib,
  libnotify,
  udisks,
  rustc,
}:
let
  # Three of the libraries use two things that are standard from Rust 1.100. NixOS 26.11 has 1.99,
  # which has them switched off. They are switched on for those libraries only. Nothing of this
  # is used once nixpkgs has 1.100.
  older = lib.versionOlder rustc.version "1.100.0";
  switches = {
    gpui_scheduler = "drop_guard";
    gpui = "drop_guard";
    gpui_platform_linux = "trim_prefix_suffix";
  };
in
rustPlatform.buildRustPackage (finalAttrs: {
  pname = "rustyfiles";
  version = "1.3.3";

  src = fetchFromGitHub {
    owner = "gelenmedya";
    repo = "rustyfiles";
    rev = "48f83e57806906555b5ee7b90ce68cb0fa569a94"; # v1.3.3
    hash = "sha256-MaLEKbLnNuR5rkLaK97W+N4E5/jAsef+7PNgDYlglts=";
  };

  cargoHash = "sha256-88QBbsKSiSKzO5QAOnX2xBtPrmWvdv29RMplcNwEP/k=";

  # Upstream replaces one crate that nothing uses. It is therefore not among the fetched
  # dependencies, and cargo cannot resolve the line without the network.
  postPatch = ''
    grep -q '^gpui_bench_metrics = ' Cargo.toml
    sed -i '/^gpui_bench_metrics = /d' Cargo.toml
  '';

  cargoBuildFlags = [
    "-p"
    "rf-app"
    "--bin"
    "rustyfiles"
  ];
  # Upstream's own CI runs its tests, most of which are for Windows.
  doCheck = false;

  nativeBuildInputs = [
    pkg-config
    patchelf
    makeWrapper
  ];
  buildInputs = [
    fontconfig
    freetype
    libxkbcommon
    wayland
    libx11
    libxcb
    zstd
  ];
  env = {
    ZSTD_SYS_USE_PKG_CONFIG = true;
  }
  // lib.optionalAttrs older { RUSTC_BOOTSTRAP = lib.concatStringsSep "," (lib.attrNames switches); };

  preBuild = lib.optionalString older (
    lib.concatStrings (
      lib.mapAttrsToList (crate: feature: ''
        sed -i '1i #![feature(${feature})]' "$NIX_BUILD_TOP/$(stripHash "$cargoDeps")"/*/${crate}-0.3.0/src/${crate}.rs
      '') switches
    )
  );

  postInstall = ''
    install -Dm644 ${./com.rustyfiles.linux.desktop} $out/share/applications/com.rustyfiles.linux.desktop
    install -Dm644 crates/rf-app/assets/rustyfiles.png $out/share/icons/hicolor/256x256/apps/rustyfiles.png
    install -Dm644 crates/rf-app/assets/rustyfiles.svg $out/share/icons/hicolor/scalable/apps/rustyfiles.svg
    install -Dm644 LICENSE $out/share/licenses/rustyfiles/LICENSE
  '';

  # The window is drawn with libraries that are opened while the program runs.
  postFixup = ''
    patchelf --add-rpath ${
      lib.makeLibraryPath [
        vulkan-loader
        libglvnd
        wayland
        libxkbcommon
        libx11
        libxcb
        libxcursor
        libxi
      ]
    } $out/bin/rustyfiles
    wrapProgram $out/bin/rustyfiles --suffix PATH : ${
      lib.makeBinPath [
        xdg-utils
        glib
        libnotify
        udisks
      ]
    }
  '';

  meta = {
    description = "A file manager that never waits on the disk";
    homepage = "https://github.com/gelenmedya/rustyfiles";
    license = lib.licenses.mit;
    mainProgram = "rustyfiles";
    platforms = [ "x86_64-linux" ];
  };
})
