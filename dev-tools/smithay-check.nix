# Runs Smithay's tests the way its CI does (.github/workflows/ci.yml, job "test": cargo test --features "test_all_features",
# default features on) on the system of the builder, with the libraries that job installs.
# Usage: nix build --impure --expr 'import ./dev-tools/smithay-check.nix { src = ...; lock = ...; }'
{ src, lock }:
let
  pkgs = import (builtins.fetchTarball (builtins.replaceStrings [ "\n" ] [ "" ] (builtins.readFile ./nixpkgs.pin))) { system = "x86_64-linux"; };
  features = [ "test_all_features" ];
  libraries = with pkgs; [
    libdrm
    systemd
    libgbm
    libxkbcommon
    libGL
    wayland
    libinput
    dbus
    pixman
    seatd
    libdisplay-info
  ];
in
pkgs.rustPlatform.buildRustPackage {
  pname = "smithay-check";
  version = "0";
  inherit src;
  cargoLock.lockFile = lock;
  postPatch = "cp ${lock} Cargo.lock";
  buildFeatures = features;
  checkFeatures = features;
  nativeBuildInputs = [ pkgs.pkg-config ];
  buildInputs = libraries;
  # use_system_lib loads libwayland-server at run time, and other libraries are dlopened, as on CI's distribution.
  preCheck = "export LD_LIBRARY_PATH=${pkgs.lib.makeLibraryPath libraries}";
  doCheck = true;
}
