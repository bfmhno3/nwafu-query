{
  description = "nwq development environment";

  inputs = {
    nixpkgs.url = "github:NixOS/nixpkgs/nixos-unstable";
    rust-overlay = {
      url = "github:oxalica/rust-overlay";
      inputs.nixpkgs.follows = "nixpkgs";
    };
  };

  outputs = { self, nixpkgs, rust-overlay }:
    let
      systems = [ "x86_64-linux" "aarch64-linux" "x86_64-darwin" "aarch64-darwin" ];
      forAll = f: nixpkgs.lib.genAttrs systems (system: f (import nixpkgs {
        inherit system;
        overlays = [ rust-overlay.overlays.default ];
      }));
      toolchain = pkgs: pkgs.rust-bin.fromRustupToolchainFile ./rust-toolchain.toml;
      version = (builtins.fromTOML (builtins.readFile ./Cargo.toml)).workspace.package.version;
    in
    {
      packages = forAll (pkgs:
        let
          rustPlatform = pkgs.makeRustPlatform { cargo = toolchain pkgs; rustc = toolchain pkgs; };
        in
        {
          default = rustPlatform.buildRustPackage {
            pname = "nwq";
            inherit version;
            src = ./.;
            cargoLock.lockFile = ./Cargo.lock;
            cargoBuildFlags = [ "-p" "nwq" ];
            nativeBuildInputs = [ pkgs.pkg-config ];
            buildInputs = [ pkgs.zstd pkgs.sqlite ];
            # nixpkgs' cargo hook forces system AWS-LC; build the vendored one instead
            preBuild = "unset AWS_LC_SYS_USE_SYSTEM";
            doCheck = false; # CI runs the test suite; this output is for installation
            meta = {
              description = "西北农林科技大学通知公告检索工具";
              homepage = "https://github.com/bfmhno3/nwafu-query";
              license = pkgs.lib.licenses.mit;
              mainProgram = "nwq";
            };
          };
        });

      devShells = forAll (pkgs: {
        default = pkgs.mkShell {
          packages = [
            (toolchain pkgs)
            pkgs.just
            pkgs.cocogitto
            pkgs.cargo-edit
            pkgs.sqlite
          ];
        };
      });
    };
}
