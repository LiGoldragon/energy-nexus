{
  description = "Energy Nexus version 1";

  inputs.base.url = "github:LiGoldragon/build-base";

  outputs =
    { self, base }:
    base.lib.workspaceOutputs {
      cargoNix = ./Cargo.nix;

      memberChecks =
        { check, ... }:
        {
          energy-nexus-emission = check "energy-nexus-emission" [ "default" "datom" ];
        };

      extraChecks =
        { check, doc, pkgs, toolchain, workspace, ... }:
        let
          libraries = [
            "energy-nexus-core"
            "energy-nexus-emission"
            "energy-nexus-translator"
            "energy-nexus-wire"
          ];
          documentation = pkgs.lib.genAttrs libraries (
            name: doc name [ "default" ] [ "-D" "warnings" ]
          );
        in
        {
          energy-nexus-core-datom = check "energy-nexus-core" [ "default" "datom" ];
          fmt = pkgs.runCommand "energy-nexus-fmt" { nativeBuildInputs = [ toolchain ]; } ''
            cd ${self}
            cargo fmt --all -- --check
            touch "$out"
          '';
          doc = pkgs.linkFarm "energy-nexus-doc" documentation;
          nexus-dependency-boundary = import ./nix/nexus-dependency-boundary.nix {
            inherit pkgs workspace;
          };
        };
    };
}
