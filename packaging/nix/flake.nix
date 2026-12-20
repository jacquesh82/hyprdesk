{
  description = "hyprdesk, a desktop for Hyprland";

  # Hyprland 0.57 n'est que dans nixos-unstable.
  inputs.nixpkgs.url = "github:NixOS/nixpkgs/nixos-unstable";

  outputs =
    { self, nixpkgs }:
    let
      system = "x86_64-linux";
      pkgs = nixpkgs.legacyPackages.${system};
    in
    {
      packages.${system} = rec {
        hyprdesk = pkgs.callPackage ./package.nix { };
        default = hyprdesk;
      };
      # Bureau et verrouillage dans une machine NixOS jetable.
      checks.${system}.desktop = import ./test.nix { inherit self pkgs; };
      nixosModules.default = import ./module.nix self;
      formatter.${system} = pkgs.nixfmt;
    };
}
