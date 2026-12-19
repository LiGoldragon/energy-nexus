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
          energy-nexus-core = check "energy-nexus-core" [ "default" "datom" ];
          energy-nexus-emission = check "energy-nexus-emission" [ "default" "datom" ];
        };

      extraChecks =
        { pkgs, workspace, ... }:
        {
          # Keep the workspace test gate as well as the individual checks.
          test = pkgs.linkFarm "energy-nexus-test" (
            builtins.intersectAttrs workspace.workspaceMembers self.checks.${pkgs.stdenv.hostPlatform.system}
          );
          nexus-dependency-boundary = import ./nix/nexus-dependency-boundary.nix {
            inherit pkgs workspace;
          };
        };
    };
}
