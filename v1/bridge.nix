# "Show in folder" for rustyfiles (filemanager1.py). Its test runs as part of the build.
{
  lib,
  stdenv,
  python3,
  glib,
  gobject-introspection,
  wrapGAppsNoGuiHook,
  dbus,
  rustyfiles,
  dolphin,
}:
let
  python = python3.withPackages (ps: [ ps.pygobject3 ]);
in
stdenv.mkDerivation {
  pname = "rustyfiles-filemanager1";
  version = "1.0";
  src = lib.cleanSourceWith {
    src = ./.;
    filter = path: _: builtins.elem (baseNameOf path) [ "filemanager1.py" "test_filemanager1.py" ];
  };
  nativeBuildInputs = [
    gobject-introspection
    wrapGAppsNoGuiHook
  ];
  buildInputs = [
    glib
    python
  ];
  dontBuild = true;
  doCheck = true;
  nativeCheckInputs = [
    python
    dbus
    glib.bin
  ];
  checkPhase = ''
    runHook preCheck
    # A skipped bus test would pass in silence.
    command -v dbus-run-session gdbus
    python3 -c 'from gi.repository import Gio'
    python3 -m unittest -v test_filemanager1
    runHook postCheck
  '';
  installPhase = ''
    runHook preInstall
    install -Dm644 filemanager1.py $out/lib/rustyfiles/filemanager1.py
    mkdir -p $out/bin
    cat > $out/bin/rustyfiles-filemanager1 <<SH
    #!${stdenv.shell}
    exec ${python}/bin/python3 $out/lib/rustyfiles/filemanager1.py --manager ${lib.getExe rustyfiles} --other ${dolphin}/bin/dolphin
    SH
    chmod +x $out/bin/rustyfiles-filemanager1
    # The same file name as Dolphin's, so that this one takes its place (see module.nix).
    mkdir -p $out/share/dbus-1/services
    cat > $out/share/dbus-1/services/org.kde.dolphin.FileManager1.service <<SERVICE
    [D-BUS Service]
    Name=org.freedesktop.FileManager1
    Exec=$out/bin/rustyfiles-filemanager1
    SystemdService=rustyfiles-filemanager1.service
    SERVICE
    runHook postInstall
  '';
  meta.mainProgram = "rustyfiles-filemanager1";
}
