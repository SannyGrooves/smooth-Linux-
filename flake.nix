{
  description = "Smooth, a bar and a pill in place of the taskbar. This flake holds the version for Linux and NixOS";

  inputs.nixpkgs.url = "https://channels.nixos.org/nixos-26.11/nixexprs.tar.xz";

  outputs =
    { self, nixpkgs }:
    let
      inherit (nixpkgs) lib;
      systems = [
        "x86_64-linux"
        "aarch64-linux"
      ];
      each = f: lib.genAttrs systems (system: f nixpkgs.legacyPackages.${system});
    in
    {
      overlays.default = final: _: { smooth = final.callPackage ./nix/package.nix { }; };

      packages = each (pkgs: rec {
        smooth = pkgs.callPackage ./nix/package.nix { };
        default = smooth;
      });

      nixosModules = rec {
        smooth = ./nix/module.nix;
        default = smooth;
      };

      devShells = each (pkgs: {
        default = pkgs.mkShell {
          inputsFrom = [ self.packages.${pkgs.stdenv.hostPlatform.system}.smooth ];
          packages = [
            pkgs.clippy
            pkgs.rust-analyzer
            pkgs.rustfmt
          ];
        };
      });

      checks = each (pkgs: import ./nix/checks.nix { inherit pkgs self; });

      formatter = each (pkgs: pkgs.nixfmt);
    };
}
