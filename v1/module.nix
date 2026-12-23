# programs.rustyfiles: installs rustyfiles and, unless told otherwise, makes it the file manager.
# Made for KDE Plasma.
{
  config,
  lib,
  pkgs,
  ...
}:
let
  cfg = config.programs.rustyfiles;
  entry = "com.rustyfiles.linux.desktop";

  # "Show in folder". rustyfiles does not answer it, and Dolphin would: this takes its place.
  bridge = pkgs.callPackage ./bridge.nix {
    rustyfiles = cfg.package;
    inherit (pkgs.kdePackages) dolphin;
  };

  # Meta+E is Dolphin's in Plasma. It moves to rustyfiles: Plasma's shortcut service reads it from
  # the .desktop entries.
  keys = lib.hiPrio (
    pkgs.runCommand "rustyfiles-key" { } ''
      for dir in applications kglobalaccel; do
        mkdir -p $out/share/$dir
        substitute ${pkgs.kdePackages.dolphin}/share/applications/org.kde.dolphin.desktop \
          $out/share/$dir/org.kde.dolphin.desktop --replace-fail "X-KDE-Shortcuts=Meta+E" ""
        sed 's/^Exec=rustyfiles %F$/&\nX-KDE-Shortcuts=Meta+E/' \
          ${cfg.package}/share/applications/${entry} > $out/share/$dir/${entry}
        grep -qx 'X-KDE-Shortcuts=Meta+E' $out/share/$dir/${entry}
      done
    ''
  );
in
{
  options.programs.rustyfiles = {
    enable = lib.mkEnableOption "rustyfiles, a file manager";

    package = lib.mkOption {
      type = lib.types.package;
      default = pkgs.callPackage ./package.nix { };
      defaultText = lib.literalExpression "pkgs.callPackage ./package.nix { }";
      description = "The rustyfiles to install.";
    };

    defaultFileManager = lib.mkOption {
      type = lib.types.bool;
      default = true;
      description = "Open folders, \"Show in folder\" and, on Plasma, Meta+E with rustyfiles.";
    };
  };

  config = lib.mkIf cfg.enable (
    lib.mkMerge [
      { environment.systemPackages = [ cfg.package ]; }

      (lib.mkIf cfg.defaultFileManager {
        environment.systemPackages = [
          (lib.hiPrio bridge)
        ]
        ++ lib.optional config.services.desktopManager.plasma6.enable keys;

        # What opens a folder: from the desktop, the browser's downloads, other programs.
        xdg.mime.defaultApplications."inode/directory" = entry;

        systemd.user.services.rustyfiles-filemanager1 = {
          description = "Show in folder, answered by rustyfiles";
          partOf = [ "graphical-session.target" ];
          # The session's own PATH, so that rustyfiles can start other programs.
          enableDefaultPath = false;
          serviceConfig = {
            Type = "dbus";
            BusName = "org.freedesktop.FileManager1";
            ExecStart = lib.getExe bridge;
            # Stopping this must not close the windows it opened.
            KillMode = "process";
          };
        };
      })
    ]
  );
}
