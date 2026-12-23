# programs.rustyfiles for a NixOS system of your own: installs RustyFiles and, unless told otherwise,
# makes it the file manager. DAW-OS has its own version of this (nixdaw/modules/file-manager.nix there).
{
  config,
  lib,
  pkgs,
  ...
}:
let
  cfg = config.programs.rustyfiles;
  plasma = config.services.desktopManager.plasma6.enable;
  ours = "com.rustyfiles.linux.desktop";

  # What Plasma would give to Dolphin: Meta+E, which its shortcut service reads from the .desktop
  # entries, and "Show in folder" of other programs, which both packages have a D-Bus service for.
  plasmaFiles = lib.hiPrio (
    pkgs.runCommand "rustyfiles-instead-of-dolphin" { } ''
      dolphin=org.kde.dolphin.desktop
      for dir in applications kglobalaccel; do
        mkdir -p $out/share/$dir
        substitute ${cfg.package}/share/applications/${ours} $out/share/$dir/${ours} \
          --replace-fail "[Desktop Entry]" "[Desktop Entry]
      X-KDE-Shortcuts=Meta+E"
        substitute ${pkgs.kdePackages.dolphin}/share/applications/$dolphin $out/share/$dir/$dolphin \
          --replace-fail "X-KDE-Shortcuts=Meta+E" ""
      done
      mkdir -p $out/share/dbus-1/services
      cp ${cfg.package}/share/dbus-1/services/*.service $out/share/dbus-1/services/org.kde.dolphin.FileManager1.service
    ''
  );
in
{
  options.programs.rustyfiles = {
    enable = lib.mkEnableOption "RustyFiles, a file manager";

    package = lib.mkOption {
      type = lib.types.package;
      default = pkgs.callPackage ./package.nix { };
      defaultText = lib.literalExpression "pkgs.callPackage ./package.nix { }";
      description = "The RustyFiles to install.";
    };

    defaultFileManager = lib.mkOption {
      type = lib.types.bool;
      default = true;
      description = ''
        Open folders with RustyFiles. On Plasma it also takes Meta+E and "Show in folder" from Dolphin.
        A user's own choice in the desktop's settings still wins.
      '';
    };
  };

  config = lib.mkIf cfg.enable {
    environment.systemPackages = [
      cfg.package
    ]
    ++ lib.optionals plasma [ pkgs.kdePackages.kdialog ] # RustyFiles asks for a file or folder with it
    ++ lib.optionals (plasma && cfg.defaultFileManager) [ plasmaFiles ];

    xdg.mime.defaultApplications."inode/directory" = lib.mkIf cfg.defaultFileManager ours;
  };
}
