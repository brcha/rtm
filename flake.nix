{
  description = "Rusty Todo.txt Manager";

  inputs = {
    # Rolling channel, pinned by flake.lock. It supplies the libraries and tools, not the compiler;
    # consumers can build against their own nixpkgs with `inputs.rtm.inputs.nixpkgs.follows`.
    nixpkgs.url     = "github:NixOS/nixpkgs/nixos-unstable";
    flake-utils.url = "github:numtide/flake-utils";
    # Builds the Cargo dependencies in a derivation of their own (default.nix).
    crane.url       = "github:ipetkov/crane";
    # The Rust toolchain (default.nix) instead of nixpkgs' rustc.
    rust-overlay = {
      url = "github:oxalica/rust-overlay";
      inputs.nixpkgs.follows = "nixpkgs";
    };
  };

  outputs = { self, nixpkgs, flake-utils, crane, rust-overlay }:
    flake-utils.lib.eachDefaultSystem (system:
      let
        pkgs = nixpkgs.legacyPackages.${system};

        # The packages are defined once, in default.nix, which also defines the Rust toolchain.
        rtm = import ./default.nix {
          inherit pkgs;
          craneLib = crane.mkLib pkgs;
          rustBin = rust-overlay.lib.mkRustBin { } pkgs;
        };
        inherit (rtm) rtmcli rtmapp ci;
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

        devShells = {
          default = import ./shell.nix { inherit pkgs rtm; };
        } // nixpkgs.lib.optionalAttrs (system == "x86_64-linux") {
          # The Android SDK is unfree: its licence is accepted for this shell only, through a
          # second nixpkgs instance of which only androidenv is used.
          android = import ./shell.nix {
            inherit pkgs rtm;
            inherit (import nixpkgs {
              inherit system;
              config = { android_sdk.accept_license = true; allowUnfree = true; };
            }) androidenv;
          };
        };
      }
    );
}
