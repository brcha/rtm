{
  description = "Rusty Todo.txt Manager";

  inputs = {
    # Rolling channel, pinned by flake.lock. The build needs rustc 1.95 or later (egui 0.37);
    # consumers can build against their own nixpkgs with `inputs.rtm.inputs.nixpkgs.follows`.
    nixpkgs.url     = "github:NixOS/nixpkgs/nixos-unstable";
    flake-utils.url = "github:numtide/flake-utils";
    # Builds the Cargo dependencies in a derivation of their own (default.nix).
    crane.url       = "github:ipetkov/crane";
  };

  outputs = { self, nixpkgs, flake-utils, crane }:
    flake-utils.lib.eachDefaultSystem (system:
      let
        pkgs = nixpkgs.legacyPackages.${system};

        # The packages are defined once, in default.nix.
        inherit (import ./default.nix { inherit pkgs; craneLib = crane.mkLib pkgs; }) rtmcli rtmapp ci;
      in {
        packages = {
          inherit rtmcli rtmapp;
          default = rtmcli;
        };

        apps = {
          rtmcli = flake-utils.lib.mkApp { drv = rtmcli; };
          rtmapp = flake-utils.lib.mkApp { drv = rtmapp; };
          default = flake-utils.lib.mkApp { drv = rtmcli; };
        };

        # What nix.yml builds: both packages without LTO, tests included.
        checks = { inherit (ci) rtmcli rtmapp; };

        devShells.default = import ./shell.nix { inherit pkgs; };
      }
    );
}
