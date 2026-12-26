{
  description = "The Energy Nexus and its translator";

  inputs = {
    base.url = "github:LiGoldragon/build-base/a019d3d7daedec5f799fbd11ec85b432a36eb15a";
    ethos-zero = {
      url = "github:LiGoldragon/ethos-zero/75fa8a10689914efbead641e12c85e787e719a79";
      inputs.base.follows = "base";
    };
  };

  # Cargo.nix is generated from Cargo.lock and committed:
  #   nix run github:LiGoldragon/build-base#crate2nix -- generate
  outputs =
    { base, ethos-zero, ... }:
    base.lib.workspaceOutputs {
      cargoNix = ./Cargo.nix;
      extraChecks =
        { check, pkgs, toolchain, ... }:
        {
          core-datom = check "energy-nexus-core" [ "default" "datom" ];
          emission-emit = check "energy-nexus-emission" [ "default" "emit" ];
          signal-datom = check "signal-energy-nexus" [ "default" "datom" ];
          # Each committed generation is what its Ethos generates.
          generated = pkgs.runCommand "energy-nexus-generated" { } ''
            export XDG_CONFIG_HOME=${./checks/configuration}
            for source in ${./crates}/*/ethos/*.ethos; do
              crate="$(dirname "$(dirname "$source")")"
              ${
                ethos-zero.packages.${pkgs.stdenv.hostPlatform.system}.default
              }/bin/ethos-zero "Generate.{ [ $source ] $TMPDIR }" | grep '^Generated'
              cmp "$TMPDIR/$(basename "$source" .ethos).rs" "$crate/src/generated/$(basename "$source" .ethos).rs"
            done
            touch "$out"
          '';
          fmt = pkgs.runCommand "energy-nexus-fmt" { nativeBuildInputs = [ toolchain ]; } ''
            export HOME="$TMPDIR"
            cd ${./.}
            cargo fmt --all --check
            touch "$out"
          '';
        };
    };
}
