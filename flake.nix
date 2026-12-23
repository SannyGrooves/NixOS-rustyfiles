{
  description = "RustyFiles, a file manager that never waits on the disk, packaged for NixOS";

  # The same release as DAW-OS (nixdaw/flake.lock there).
  inputs.nixpkgs.url = "https://channels.nixos.org/nixos-26.11/nixexprs.tar.xz";

  outputs =
    { self, nixpkgs }:
    let
      lib = nixpkgs.lib;
      each =
        make:
        lib.genAttrs [ "x86_64-linux" "aarch64-linux" ] (system: make nixpkgs.legacyPackages.${system});
    in
    {
      packages = each (pkgs: rec {
        rustyfiles = pkgs.callPackage ./nix/package.nix { };
        default = rustyfiles;
      });

      # programs.rustyfiles.enable = true; (nix/module.nix)
      nixosModules = rec {
        rustyfiles = ./nix/module.nix;
        default = rustyfiles;
      };

      devShells = each (
        pkgs:
        let
          package = self.packages.${pkgs.stdenv.hostPlatform.system}.rustyfiles;
        in
        {
          default = pkgs.mkShell {
            inputsFrom = [ package ];
            # (no clippy: NixOS has it ready-made for its standard Rust only, and this one takes long to compile)
            packages = package.helpers ++ [
              pkgs.rust-analyzer
            ];
            LD_LIBRARY_PATH = lib.makeLibraryPath package.runtimeLibraries;
          };
        }
      );
    };
}
