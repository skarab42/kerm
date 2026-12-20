{
  description = "kerm — a modular suite of terminal apps for kSuite";

  inputs = {
    nixpkgs.url = "github:NixOS/nixpkgs/nixos-unstable";
    rust-overlay = {
      url = "github:oxalica/rust-overlay";
      inputs.nixpkgs.follows = "nixpkgs";
    };
  };

  outputs = { self, nixpkgs, rust-overlay }:
    let
      forAllSystems = nixpkgs.lib.genAttrs [
        "x86_64-linux"
        "aarch64-linux"
        "aarch64-darwin"
        # x86_64-darwin is deprecated in nixpkgs 26.11 ("not expected to function").
      ];

      version = (builtins.fromTOML (builtins.readFile ./Cargo.toml)).workspace.package.version;

      perSystem = system:
        let
          inherit (nixpkgs) lib;
          pkgs = import nixpkgs {
            inherit system;
            overlays = [ rust-overlay.overlays.default ];
          };

          # Nightly toolchain (rustfmt & clippy included) pinned by ./rust-toolchain.toml.
          toolchain = pkgs.rust-bin.fromRustupToolchainFile ./rust-toolchain.toml;

          rustPlatform = pkgs.makeRustPlatform {
            # The toolchain derivation ships bin/cargo, bin/rustc and bin/clippy-driver.
            cargo = toolchain;
            rustc = toolchain;
          };

          # Native build inputs for every cargo build:
          # - pkg-config: alsa-sys (cpal audio backend) discovery
          # - bindgenHook: libclang for v4l2-sys-mit (nokhwa camera backend)
          # - cmake: aws-lc-sys (TLS backend pulled in by reqwest & turn-client-rustls)
          nativeDeps = [
            pkgs.pkg-config
            pkgs.cmake
            pkgs.rustPlatform.bindgenHook
          ];

          # Linux needs alsa-lib for cpal. On Darwin, macOS frameworks (CoreAudio,
          # AVFoundation, ...) required by cpal & nokhwa are all provided by the
          # apple-sdk already included in the Darwin stdenv — nothing to add.
          buildDeps = lib.optionals pkgs.stdenv.hostPlatform.isLinux [ pkgs.alsa-lib ];

          # Shared arguments for every cargo derivation over the workspace.
          commonArgs = {
            src = self;
            inherit version;
            cargoLock.lockFile = ./Cargo.lock;
            nativeBuildInputs = nativeDeps;
            buildInputs = buildDeps;
            env.CARGO_NET_OFFLINE = "true";
            # nixpkgs' cargo-setup-hook defaults to system libraries
            # (AWS_LC_SYS_USE_SYSTEM=1, OPENSSL_NO_VENDOR=1, ...). nixpkgs' aws-lc
            # does not satisfy aws-lc-sys 0.47's version expectations, so build the
            # crate's own pinned AWS-LC sources with cmake instead.
            dontCargoUseSystemLibs = true;
          };

          # Build one workspace app, installing only its own binary.
          # Tests are not run here (doCheck defaults to true in buildRustPackage):
          # they run once in checks.test, with the CA bundle they need.
          mkKerm = pname: cargoToml:
            rustPlatform.buildRustPackage (commonArgs // {
              inherit pname;
              cargoBuildFlags = [ "--locked" "--package" pname ];
              doCheck = false;
              meta = {
                description = (builtins.fromTOML (builtins.readFile cargoToml)).package.description;
                # workspace.package.license = "MIT OR Apache-2.0"
                license = with lib.licenses; [ mit asl20 ];
                mainProgram = pname;
              };
            });

          packages = rec {
            kerm-chat = mkKerm "kerm-chat" ./crates/apps/kerm-chat/Cargo.toml;
            kerm-meet = mkKerm "kerm-meet" ./crates/apps/kerm-meet/Cargo.toml;
            default = kerm-chat;
          };
        in
        {
          inherit packages;

          apps = {
            kerm-chat = {
              type = "app";
              program = "${packages.kerm-chat}/bin/kerm-chat";
            };
            kerm-meet = {
              type = "app";
              program = "${packages.kerm-meet}/bin/kerm-meet";
            };
          };

          # Offline subset of the repo's verification gates (AGENTS.md) exposed as flake checks.
          # Omits cargo doc, online cargo-deny advisories, and DRY checks (see CONTRIBUTING.md).
          checks = {
            fmt = pkgs.stdenv.mkDerivation {
              name = "kerm-fmt-check";
              src = self;
              nativeBuildInputs = [ toolchain ];
              dontConfigure = true;
              dontBuild = true;
              doCheck = true;
              checkPhase = ''
                cargo fmt --all -- --check
              '';
              installPhase = ''
                mkdir $out
              '';
            };

            clippy = rustPlatform.buildRustPackage (commonArgs // {
              pname = "kerm-clippy-check";
              nativeBuildInputs = nativeDeps ++ [ toolchain ];
              dontBuild = true;
              doCheck = true;
              checkPhase = ''
                runHook preCheck
                cargo clippy --workspace --all-targets --all-features --locked --offline -- -D warnings
                runHook postCheck
              '';
              installPhase = ''
                mkdir $out
              '';
            });

            test = rustPlatform.buildRustPackage (commonArgs // {
              pname = "kerm-test";
              env = commonArgs.env // {
                # rustls-platform-verifier finds no system CA store in the sandbox.
                SSL_CERT_FILE = "${pkgs.cacert}/etc/ssl/certs/ca-bundle.crt";
              };
              dontBuild = true;
              doCheck = true;
              # Match the repo test profile (dev) while keeping buildRustPackage's offline cargo test.
              checkType = "debug";
              cargoCheckFlags = [ "--workspace" "--locked" ];
              installPhase = ''
                mkdir $out
              '';
            });

            # Advisories need to download the RUSTSEC database, which is impossible
            # inside the Nix sandbox: only bans, licenses and sources are checked here.
            deny = rustPlatform.buildRustPackage (commonArgs // {
              pname = "kerm-deny-check";
              nativeBuildInputs = [ toolchain pkgs.cargo-deny ];
              dontBuild = true;
              doCheck = true;
              checkPhase = ''
                runHook preCheck
                cargo deny --offline check bans licenses sources
                runHook postCheck
              '';
              installPhase = ''
                mkdir $out
              '';
            });
          };

          devShells.default = pkgs.mkShell {
            packages = [
              toolchain
              pkgs.pkg-config
              pkgs.cmake
              pkgs.cargo-deny
              pkgs.cargo-nextest
              pkgs.rustPlatform.bindgenHook
            ];
            buildInputs = buildDeps;
          };
        };
    in
    {
      packages = forAllSystems (system: (perSystem system).packages);
      apps = forAllSystems (system: (perSystem system).apps);
      checks = forAllSystems (system: (perSystem system).checks);
      devShells = forAllSystems (system: (perSystem system).devShells);
    };
}
