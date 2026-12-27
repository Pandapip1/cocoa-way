# Runs Smithay's tests for the backend_drm + wayland_frontend feature set on the system of the builder.
# Usage: nix build --impure --expr 'import ./dev-tools/smithay-check.nix { src = ...; lock = ...; }'
{ src, lock }:
let
  pkgs = import (builtins.fetchTarball (builtins.replaceStrings [ "\n" ] [ "" ] (builtins.readFile ./nixpkgs.pin))) { system = "x86_64-linux"; };
  features = [ "backend_drm" "wayland_frontend" "renderer_test" ];
in
pkgs.rustPlatform.buildRustPackage {
  pname = "smithay-check";
  version = "0";
  inherit src;
  cargoLock.lockFile = lock;
  postPatch = "cp ${lock} Cargo.lock";
  buildNoDefaultFeatures = true;
  buildFeatures = features;
  checkNoDefaultFeatures = true;
  checkFeatures = features;
  nativeBuildInputs = [ pkgs.pkg-config ];
  buildInputs = [ pkgs.libdrm pkgs.libxkbcommon ];
  doCheck = true;
}
