{
  description = "Energy Nexus version 1";
  inputs = {
    nixpkgs.url = "github:NixOS/nixpkgs/nixpkgs-unstable";
    flake-utils.url = "github:numtide/flake-utils";
    rust-build = { url = "github:LiGoldragon/rust-build"; inputs.nixpkgs.follows = "nixpkgs"; };
  };
  outputs = { nixpkgs, flake-utils, rust-build, ... }:
    flake-utils.lib.eachDefaultSystem (system: let
      pkgs = import nixpkgs { inherit system; };
      rust = rust-build.lib.${system}.fromPkgs pkgs;
      source = ./.;
      cargoArtifacts = rust.craneLib.buildDepsOnly { src = source; };
      package = rust.craneLib.buildPackage { src = source; inherit cargoArtifacts; cargoExtraArgs = "--workspace"; };
    in {
      packages.default = package;
      checks.test = rust.craneLib.cargoTest { src = source; inherit cargoArtifacts; cargoTestExtraArgs = "--workspace -- --nocapture"; };
      checks.nexus-dependency-boundary = rust.craneLib.mkCargoDerivation {
        pname = "energy-nexus-dependency-boundary"; version = "0.1.0"; src = source; inherit cargoArtifacts;
        buildPhaseCargoCommand = ''
          # Flow's library types (the reminder Address) come with Flow's own
          # crate, flow-ethos, which depends on Datom Codec and Protos; the
          # daemon uses neither, so the tree is read without that crate.
          cargo tree --locked -p energy-nexus-daemon -e normal --prune flow-ethos > daemon-tree
          if grep -E 'datom-codec|serde_json|protos' daemon-tree; then
            echo "text or JSON dependency reached the Nexus process" >&2
            exit 1
          fi
        '';
        installPhaseCommand = ''mkdir -p "$out"; cp daemon-tree "$out/daemon-tree.txt"'';
      };
    });
}
