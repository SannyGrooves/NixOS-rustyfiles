# RustyFiles for Linux. Also used by DAW-OS (github.com/SannyGrooves/Nix-DAW-OS), which calls this
# file with its own nixpkgs.
{
  lib,
  stdenv,
  rustPackages_1_100, # the interface library (rf-gpui) names 1.100 in its rust-toolchain.toml
  pkg-config,
  makeBinaryWrapper,
  makeDesktopItem,
  copyDesktopItems,
  fontconfig,
  freetype,
  libGL,
  libxcb,
  libxkbcommon,
  vulkan-loader,
  wayland,
  zstd,
  ffmpeg-headless,
  glib,
  libnotify,
  poppler-utils,
  udisks,
  xdg-utils,
}:
let
  # Loaded by name while the program runs, so the linker does not see them.
  runtimeLibraries = [
    libGL
    libxkbcommon
    vulkan-loader
    wayland
  ];
  # ffmpeg and ffprobe; gio, gsettings and gdbus; notify-send; pdfinfo and pdftoppm; udisksctl; xdg-mime and xdg-open.
  helpers = [
    ffmpeg-headless
    glib
    libnotify
    poppler-utils
    udisks
    xdg-utils
  ];
in
rustPackages_1_100.rustPlatform.buildRustPackage {
  pname = "rustyfiles";
  version = (lib.importTOML ../Cargo.toml).workspace.package.version;

  # Only what the build reads: a change in the documentation does not compile everything again.
  src = lib.fileset.toSource {
    root = ../.;
    fileset = lib.fileset.unions [
      ../Cargo.toml
      ../Cargo.lock
      ../LICENSE
      ../THIRD-PARTY-NOTICES.md
      ../crates
      ../tools
      ../vendor
    ];
  };

  cargoHash = "sha256-LmLHXFBd8RSyXy2eCQ4PeCuLI95BImYllh49dSTV4ws=";

  # Cargo.toml also patches a crate that nothing here uses. The vendored sources leave it out, and an
  # offline build stops at a patch that it cannot find.
  postPatch = ''
    sed -i '/^gpui_bench_metrics = /d' Cargo.toml
  '';

  cargoBuildFlags = [
    "--package=rf-app"
    "--bin=rustyfiles"
  ];
  # The tests of the Linux layer need a home folder and a real /proc: `cargo test --locked -p rf-linux`.
  doCheck = false;

  nativeBuildInputs = [
    pkg-config
    makeBinaryWrapper
    copyDesktopItems
  ];
  buildInputs = [
    fontconfig
    freetype
    libxcb
    libxkbcommon
    wayland
    zstd
  ];

  # The file name is the ID that the program looks for (rf-linux, default_fm::DESKTOP_ID) and the
  # name its windows carry, so that the taskbar finds the icon.
  desktopItems = [
    (makeDesktopItem {
      name = "com.rustyfiles.linux";
      desktopName = "RustyFiles";
      genericName = "File Manager";
      comment = "File manager that never waits on the disk";
      exec = "rustyfiles %U";
      icon = "rustyfiles";
      categories = [
        "System"
        "FileTools"
        "FileManager"
        "Utility"
      ];
      mimeTypes = [ "inode/directory" ];
      keywords = [
        "file"
        "manager"
        "explorer"
        "files"
      ];
      startupNotify = true;
      startupWMClass = "com.rustyfiles.linux";
    })
  ];

  postInstall = ''
    install -Dm644 crates/rf-app/assets/rustyfiles.png $out/share/icons/hicolor/256x256/apps/rustyfiles.png
    install -Dm644 crates/rf-app/assets/rustyfiles.svg $out/share/icons/hicolor/scalable/apps/rustyfiles.svg
    install -Dm644 -t $out/share/doc/rustyfiles LICENSE THIRD-PARTY-NOTICES.md
    # "Show in folder" of other programs. It opens the file manager that the user chose, whichever that is.
    mkdir -p $out/share/dbus-1/services
    cat > $out/share/dbus-1/services/com.rustyfiles.linux.FileManager1.service <<EOF
    [D-BUS Service]
    Name=org.freedesktop.FileManager1
    Exec=$out/bin/rustyfiles --file-manager-service
    EOF
  '';

  # Suffix: a program of the running system goes before the one from this package.
  postFixup = ''
    patchelf --add-rpath ${lib.makeLibraryPath runtimeLibraries} $out/bin/rustyfiles
    wrapProgram $out/bin/rustyfiles --suffix PATH : ${lib.makeBinPath helpers}
  '';

  passthru = { inherit runtimeLibraries helpers; };

  meta = {
    description = "File manager that never waits on the disk";
    homepage = "https://github.com/SannyGrooves/NixOS-rustyfiles";
    license = lib.licenses.mit;
    mainProgram = "rustyfiles";
    platforms = [
      "x86_64-linux"
      "aarch64-linux"
    ];
  };
}
