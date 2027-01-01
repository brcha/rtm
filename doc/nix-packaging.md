# Nix Packaging

- **`default.nix`** — the packages, defined once, built through the flake: `nix build .#rtmcli`,
  `nix build .#rtmapp`.
- **`flake.nix`** — the flake entry point: `nix build .#rtmcli`, `nix build .#rtmapp`. It imports
  the packages from `default.nix` and the dev shell from `shell.nix`, both with its pinned nixpkgs,
  and defines the apps and the nixpkgs instance of the Android shell itself. It covers flake-utils'
  default systems: `x86_64-linux`, `aarch64-linux` and `aarch64-darwin`, not Intel Macs
  (`x86_64-darwin`).
- **`shell.nix`** — the dev shell, defined once (see Dev shell); it takes the toolchain and
  `eguiDeps` from `default.nix` (`toolchain` and `rtmapp.eguiDeps`, a `passthru`).
- **`Cargo.lock` must stay committed** — crane's `vendorCargoDeps` reads it to fetch the crates.
- **Two-stage build:** both packages are built with [crane](https://crane.dev) (`buildCrate` in
  `default.nix`). `buildDepsOnly` first compiles the dependencies from a copy of the workspace whose
  `.rs` files (`build.rs` included) are empty programs, and stores cargo's `target/` as a zstd
  tarball (the `-deps` derivation); `buildPackage` unpacks it and compiles only the workspace
  crates. The `-deps` derivation changes only with `Cargo.lock`, the `Cargo.toml` files
  (dependencies, features, targets, crate versions, so a version bump rebuilds them once), the
  nixpkgs pin and crane, so a source change does not recompile the dependencies. Both stages must run the same cargo commands (the same `-p`,
  features and profile) for the dependencies to be reused; a third-party crate in the package
  stage's `Compiling` lines means they differ. `buildCrate` therefore sets all of them, the cargo
  profile (`CARGO_PROFILE`) included, once in `common`, which both stages read; never through
  `overrideAttrs` on the finished package, which reaches only the package stage. Unlike
  `buildRustPackage`, crane does not use `cargo-auditable`, so the Nix binaries carry no embedded
  dependency list.
- **CI build profile:** the flake's `checks` (`ci.rtmcli` and `ci.rtmapp` in `default.nix`, with a
  `-ci` suffix on their names) build both packages with `[profile.ci]` from the root `Cargo.toml`:
  it inherits `release` but turns LTO off and uses 16 codegen units. With full LTO every link,
  each test binary's included, re-optimises all the dependencies; without it a source change
  takes 43 s instead of 126 s for `rtmcli` and 31 s instead of 215 s for `rtmapp` (package stage,
  4 cores). Thin LTO was slower than none. The packages users install (`.#rtmcli`, `.#rtmapp`) and
  the release packages keep `[profile.release]` (full LTO, 1 codegen unit); the installed ones
  leave `CARGO_PROFILE` unset (crane's default, `release`), so the CI variants do not change their
  derivations.
  `cargo build --profile ci` reproduces the CI build outside Nix.
- **`rtmapp` package (Linux and macOS):** no native build inputs; on Linux `eguiDeps` are added to
  the binary's rpath with `patchelf --add-rpath` in `postFixup` (after the rpath shrinking, which
  would drop them); on macOS the system frameworks come from stdenv's Apple SDK, and the result is
  a plain binary under `bin/`, not an app bundle (the dmg comes from `scripts/build-macos.sh`).
  `postInstall` installs `rtmapp/assets/rtmapp.desktop`, the hicolor icons (PNGs from 16 to 512 px and the scalable SVG, see [the desktop app](rtmapp.md)) and
  `Inter-LICENSE.txt` (under `share/licenses/rtmapp`).
- **Metadata from `Cargo.toml` (RTM-75):** nothing about the packages is hard-coded in the Nix
  files. `fromCargo` in `default.nix` takes `pname`, `version`, `meta.description`,
  `meta.license` (an SPDX ID; an unknown one fails evaluation) and `meta.homepage` (from
  `repository`) from each crate's `[package]`; only what Cargo has no field for (platforms,
  `mainProgram`, build flags) is written in Nix. The Cargo `description` is also the deb summary.
- **No update check (RTM-137, RTM-138):** `rtmcli` and `rtmapp` are built with
  `--no-default-features` (`cargoExtraArgs` in `buildCrate`), which leaves out their default
  `update-check` feature, so the packages never make a network request: `rtmcli check-update` says
  to update through the package manager instead, and `rtmapp` has no update notice and no update
  settings. Nix users update through their flake inputs or nixpkgs. The flag applies to the check
  phase's tests too.
- **Tests in the build (RTM-71):** the check phase runs the sync tests, so `gitMinimal`, `pijul` and
  `openssh` (the Pijul sync test signs through a scratch `ssh-agent`) are `nativeCheckInputs`;
  `rtmcli` also runs the tests of `todotxt`, `rtmsync` and `rtmmcp` (the libraries it links), with
  `RTM_REQUIRE_PIJUL` set so the Pijul tests cannot skip themselves. `rtmapp`'s test of its SSH
  key reads the generated key with `ssh-keygen`, so it has `openssh` too, with
  `RTM_REQUIRE_SSH_KEYGEN` set so that test cannot skip itself. The tests run in both the
  packages and the checks (the same definitions); CI runs them in the checks. At
  run time both packages use `git`/`pijul` from the user's `PATH`; they are not wrapped.
- **CI:** `.github/workflows/nix.yml` runs `nix flake check`, which builds the checks (both
  packages with the CI build profile, tests included) and evaluates the packages, apps and dev
  shell, for pushes to `main` that change more than Markdown and pull requests against `main` or
  `releases/**` (RTM-78) that change one of its inputs (RTM-76, RTM-82; see "Which changes start
  which build" in [CI](ci.md)). Pushes to `main` and pull requests against a release branch build
  on Linux and macOS; pull requests against `main` build on Linux, and on macOS too when they
  change the dependencies or the Nix files. The builds share the Cachix cache `rtm` (see "Nix
  cache" in [CI](ci.md)), so a run compiles only what no earlier run has built. It does not build
  the installed packages themselves: they differ from the checks only in the cargo profile, and
  `release.yml` covers the LTO link of both binaries whenever it builds: on pull requests
  against a release branch that change one of its inputs, on pull requests against `main` that
  change a packaging file, and in the dry run before a release branch is cut.
  CI builds `default.nix` only through the flake, with its pin; it never runs `nix-build`, which
  takes the caller's `<nixpkgs>`.
- **Rust toolchain:** rust-overlay's latest stable (`stable.latest.default`) at the revision locked
  in `flake.lock`, defined once in `default.nix` and the same for the packages, the flake's checks
  and the dev shell; nixpkgs' `rustc` is not used. The shell adds the `rust-src` and
  `rust-analyzer` components, so nixpkgs' `rust-analyzer` (which brings its own standard library
  source) stays out. It is a flake input whose nixpkgs follows ours; consumers can override it with
  `inputs.rtm.inputs.rust-overlay.follows`. Outside the flake, `default.nix` reads rust-overlay's
  locked revision from `flake.lock`, as it does crane's. The compiler moves only when that input is
  bumped. `rust.yml` and `release.yml` use rustup's stable toolchain, close to it but not pinned
  with it. Release branches before this change take the compiler from nixpkgs.
- **crane:** a flake input (`github:ipetkov/crane`, no inputs of its own), so it is locked in
  `flake.lock` with nixpkgs and moves with `nix flake update`; consumers can override it with
  `inputs.rtm.inputs.crane.follows`. Outside the flake (`nix-build`), `default.nix` is called
  without `craneLib` and reads crane's locked revision from `flake.lock`, as `shell.nix` does for
  nixpkgs. crane builds with the Rust toolchain above, and needs Nix ≥ 2.31.2 and a nixpkgs newer than
  25.11.
- **nixpkgs pin:** the flake follows `nixos-unstable`, so no stable release needs a channel
  switch; `flake.lock` pins the revision that CI and the dev shell build with. A consumer builds
  rtm against their own nixpkgs, a stable channel included, with
  `inputs.rtm.inputs.nixpkgs.follows = "nixpkgs";`. That nixpkgs decides the libraries, no longer
  the compiler; CI builds only the locked revision. Outside the flake (`nix-build`), `default.nix`
  uses the caller's `<nixpkgs>`, while `shell.nix` called without `pkgs` uses the revision locked
  in `flake.lock`.
- **Android shell:** `nix develop .#android`, for `x86_64-linux` only; direnv does not load it and
  `nix-shell` does not offer it. It is the default shell plus the Android SDK and NDK from
  nixpkgs' `androidenv` (platform, build-tools and NDK versions are the bindings at the top of
  `shell.nix`; no emulator, system images or SDK cmake), the toolchain with the
  `aarch64-linux-android` target, JDK 21, Gradle 9 running on it, `cargo-ndk` and `perl`. The SDK is
  unfree: `flake.nix` creates a second nixpkgs instance that accepts its licence, and only its
  `androidenv` is used, so the default shell and the packages stay free of it. Rust builds for
  Android go through `cargo ndk -t arm64-v8a …`, which sets the compiler and linker; plain
  `cargo build --target` does not find them. The SDK is in the read-only store: a Gradle project
  must ask for exactly the platform, build-tools and, if it names one, NDK (`ndkVersion`) the shell
  holds, or the plugin tries to install them and fails; the plugin's own default NDK is older. The
  shell points the plugin at the SDK's `aapt2` through `GRADLE_OPTS`, because the plugin's own does
  not run on NixOS. `adb` sees a phone only with the machine's own USB rules. `nix flake check`
  evaluates the shell on Linux and builds nothing of it.
- **Bumping the lock:** by hand, with `nix flake update` (or one input,
  `nix flake update nixpkgs`), in the dependency update before a minor release or when a newer
  package is needed. Bumping rust-overlay moves the compiler of every Nix build. An SDK version
  missing after a nixpkgs bump fails evaluation of the Android shell; name a version the new pin
  has. Then run `scripts/site/sync-zola-version.sh` (Vercel installs its own Zola for the website,
  pinned in `vercel.json`, and the script moves it to the lock's version), `nix flake check` and `scripts/site/check.sh`. A new Zola minor release can change the template
  language, as 0.23 did.
- **Dev shell:** `nix develop`, direnv (`use flake` in `.envrc`) and, outside the flake,
  `nix-shell` all use `shell.nix` with the nixpkgs pinned in `flake.lock`: the flake passes its
  `pkgs`, and called without one `shell.nix` reads the lock file itself (finding the node through
  `nodes.root.inputs.nixpkgs`), so every entry point gets the same nixpkgs as `nix develop` and
  the Nix builds in CI (`rust.yml` uses the runner's rustup toolchain instead).
  direnv's `use flake` watches only `flake.nix` and `flake.lock`, so `.envrc` also watches
  `shell.nix` and `default.nix`; nix-direnv adds a cached shell.
  It has the Rust toolchain above (`cargo`, `rustfmt`, `clippy`, `rust-analyzer`),
  `git-cliff`, `zola`, `lychee` and `jq` (the project website, `site/`, and its checks), and
  `pijul` and `openssh` (RTM-146), so `cargo test` in the shell runs the Pijul sync test instead of
  skipping it, and `nodejs_24` for the LLM eval of the MCP tools (RTM-159, `scripts/mcp-eval.sh`,
  which runs a pinned promptfoo through `npx`). Like `nativeCheckInputs`, they are
  test tools, never `eguiDeps`. The shell sets
  `LD_LIBRARY_PATH` to `eguiDeps` on Linux only (the libraries do not exist on macOS), and sets `NIX_LDFLAGS`, `NIX_CFLAGS_LINK`, `NIX_CFLAGS_COMPILE` and `PKG_CONFIG_PATH` empty and
  `RUSTC_WRAPPER` to empty: a calling session that exports `-L/usr/lib` otherwise links against the
  system glibc instead of the shell's (the binary then fails with `GLIBC_2.xx not found`), and a
  user-configured sccache fails inside the shell.
