# The development shell, used by `nix develop` and direnv (`use flake` in .envrc), which import it
# from flake.nix with the flake's pinned nixpkgs, and by `nix-shell`. Its Rust toolchain is
# rust-overlay's latest stable, defined in default.nix like the packages'.
#
# Given `androidenv`, it is the Android shell (`nix develop .#android`): the same shell plus the
# Android SDK and NDK, the Android Rust target, a JDK, Gradle and cargo-ndk. `nix-shell` and the
# default shell leave it null and get the desktop shell only.
#
# Called without `pkgs`, it uses the nixpkgs revision locked in flake.lock rather than the
# caller's channel, so `nix-shell` gets the same packages as `nix develop` and the Nix builds in
# CI.

{ pkgs ? import (
    let
      lock = builtins.fromJSON (builtins.readFile ./flake.lock);
      # Looked up through the root's inputs: the node name can change (`nixpkgs_2`) after an
      # update or a new `follows`.
      nixpkgs = lock.nodes.${lock.nodes.root.inputs.nixpkgs}.locked;
    in
    # The URL below is GitHub's; another input type needs another fetcher.
    assert nixpkgs.type == "github";
    fetchTarball {
      url = "https://github.com/${nixpkgs.owner}/${nixpkgs.repo}/archive/${nixpkgs.rev}.tar.gz";
      sha256 = nixpkgs.narHash;
    }
  ) {}
  # flake.nix passes the result of its own default.nix call, so both share one evaluation.
, rtm ? import ./default.nix { inherit pkgs; }
  # An androidenv with the SDK licence accepted (flake.nix); null for the desktop shell.
, androidenv ? null
}:

let
  # The libraries rtmapp loads with dlopen, from its package in default.nix.
  inherit (rtm) rtmapp;

  android = androidenv != null;

  # The SDK is read-only in the store: a Gradle project must ask for exactly these.
  platformVersion = "36";
  buildToolsVersion = "36.0.0";
  ndkVersion = "30.0.16248370";
  sdk = androidenv.composeAndroidPackages {
    platformVersions = [ platformVersion ];
    buildToolsVersions = [ buildToolsVersion ];
    includeNDK = true;
    ndkVersions = [ ndkVersion ];
    includeCmake = false;
  };
  androidHome = "${sdk.androidsdk}/libexec/android-sdk";
  jdk = pkgs.jdk21;
in
pkgs.mkShell ({
  nativeBuildInputs = with pkgs; [
    # rust-analyzer from nixpkgs would bring nixpkgs' own standard library source.
    (rtm.toolchain.override ({ extensions = [ "rust-src" "rust-analyzer" ]; }
      // pkgs.lib.optionalAttrs android { targets = [ "aarch64-linux-android" ]; }))
    pkg-config
    # CHANGELOG.md on release branches (scripts/changelog.sh)
    git-cliff
    # The project website (site/) and its checks (scripts/site/check.sh)
    zola
    lychee
    jq
    # The Pijul sync test, which signs through a scratch ssh-agent; without pijul it skips itself.
    pijul
    openssh
    # The LLM eval of the MCP tools (rtmmcp/eval, scripts/mcp-eval.sh), run with promptfoo.
    nodejs_24
  ] ++ pkgs.lib.optionals android [
    sdk.androidsdk
    jdk
    # Gradle 9 runs on the newest JDK unless told otherwise.
    (pkgs.gradle_9.override { java = jdk; })
    pkgs.cargo-ndk
    # openssl-src's build script.
    pkgs.perl
  ];
  # Start from empty values instead of whatever the calling session exports: a leaked
  # `-L/usr/lib` links against the system glibc instead of the shell's, and the binary
  # then fails to start. The stdenv setup hooks append their own flags to these.
  NIX_LDFLAGS = "";
  NIX_CFLAGS_LINK = "";
  NIX_CFLAGS_COMPILE = "";
  PKG_CONFIG_PATH = "";
  # A rustc wrapper such as sccache from ~/.cargo/config.toml fails inside the shell.
  RUSTC_WRAPPER = "";
  # Linux only: the libraries do not exist on macOS, where the system frameworks are used.
  shellHook = pkgs.lib.optionalString pkgs.stdenv.hostPlatform.isLinux ''
    export LD_LIBRARY_PATH=/run/opengl-driver/lib/:${pkgs.lib.makeLibraryPath rtmapp.eguiDeps}
  '';
}
// pkgs.lib.optionalAttrs android {
  ANDROID_HOME = androidHome;
  ANDROID_NDK_HOME = "${androidHome}/ndk/${ndkVersion}";
  ANDROID_NDK_ROOT = "${androidHome}/ndk/${ndkVersion}";
  JAVA_HOME = jdk.home;
  # The plugin's own aapt2 does not run on NixOS; the SDK's does.
  GRADLE_OPTS = "-Dorg.gradle.project.android.aapt2FromMavenOverride=${androidHome}/build-tools/${buildToolsVersion}/aapt2";
})
