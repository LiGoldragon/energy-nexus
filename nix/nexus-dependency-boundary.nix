{ pkgs, workspace }:
let
  inherit (pkgs) lib;
  inherit (workspace.internal) crates filterEnabledDependencies makeDefaultTarget mergePackageFeatures;
  root = workspace.workspaceMembers.energy-nexus-daemon.packageId;
  target = makeDefaultTarget pkgs.stdenv.hostPlatform // { test = false; };
  features = mergePackageFeatures {
    packageId = root;
    features = [ "default" ];
    inherit target;
  };

  # Flow's reminder Faculty comes from flow-ethos, whose text dependencies
  # belong to Flow. Prune that branch, not any other path to the same crates.
  pruned = [ "flow-ethos" ];
  forbidden = [ "datom-codec" "serde_json" "protos" ];
  dependencies = builtins.genericClosure {
    startSet = [ { key = root; } ];
    operator =
      { key }:
      map ({ packageId, ... }: { key = packageId; }) (
        builtins.filter ({ packageId, ... }: !(builtins.elem crates.${packageId}.crateName pruned)) (
          filterEnabledDependencies {
            dependencies = crates.${key}.dependencies or [ ];
            features = features.${key} or [ ];
            inherit target;
          }
        )
      );
  };
  names = lib.sort builtins.lessThan (lib.unique (map ({ key }: crates.${key}.crateName) dependencies));
  required = [
    "energy-nexus-core"
    "energy-nexus-emission"
    "energy-nexus-wire"
    "signal-energy-nexus"
    "signal"
  ];
  missing = builtins.filter (name: !(builtins.elem name names)) required;
  violations = builtins.filter (name: builtins.any (fragment: lib.hasInfix fragment name) forbidden) names;
  inventory = pkgs.writeText "daemon-tree.txt" (lib.concatLines names);
in
assert lib.assertMsg (missing == [ ])
  "daemon dependency inventory is missing: ${lib.concatStringsSep ", " missing}";
pkgs.runCommand "energy-nexus-dependency-boundary" { } ''
  ${lib.optionalString (violations != [ ]) ''
    echo "text or JSON dependency reached the Nexus process: ${lib.concatStringsSep ", " violations}" >&2
    exit 1
  ''}
  mkdir -p "$out"
  cp ${inventory} "$out/daemon-tree.txt"
''
