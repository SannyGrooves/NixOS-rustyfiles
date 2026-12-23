{
  description = "rustyfiles, the file manager, on NixOS";

  inputs.nixpkgs.url = "https://channels.nixos.org/nixos-26.11/nixexprs.tar.xz";

  outputs =
    { self, nixpkgs }:
    let
      system = "x86_64-linux";
      pkgs = nixpkgs.legacyPackages.${system};
    in
    {
      packages.${system} = rec {
        rustyfiles = pkgs.callPackage ./package.nix { };
        filemanager1 = pkgs.callPackage ./bridge.nix {
          inherit rustyfiles;
          inherit (pkgs.kdePackages) dolphin;
        };
        default = rustyfiles;
      };

      nixosModules.default = ./module.nix;

      checks.${system} = { inherit (self.packages.${system}) rustyfiles filemanager1; };
    };
}
