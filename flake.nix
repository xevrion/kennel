{
  description = "Kennel: named tabs for your Claude Code, Codex and shell sessions";

  inputs.nixpkgs.url = "github:NixOS/nixpkgs/nixos-26.05";

  # The newest release's Linux build, not the code in this checkout:
  #   nix run github:xevrion/kennel
  #   nix profile install github:xevrion/kennel
  # desktop/packaging/nix/ has the package and its update script.
  outputs = {
    self,
    nixpkgs,
  }: let
    systems = ["x86_64-linux"];
    forEach = f: nixpkgs.lib.genAttrs systems (system: f system nixpkgs.legacyPackages.${system});
  in {
    packages = forEach (system: pkgs: {
      kennel = pkgs.callPackage ./desktop/packaging/nix/package.nix {};
      default = self.packages.${system}.kennel;
    });

    apps = forEach (system: pkgs: {
      kennel = {
        type = "app";
        program = nixpkgs.lib.getExe self.packages.${system}.kennel;
        meta.description = self.packages.${system}.kennel.meta.description;
      };
      default = self.apps.${system}.kennel;
    });
  };
}
