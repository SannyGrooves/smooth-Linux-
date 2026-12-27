{
  lib,
  rustPlatform,
  pkg-config,
  makeWrapper,
  libxkbcommon,
  inter,
  pipewire,
  wireplumber,
  xdg-utils,
}:

let
  root = ../.;
  manifest = lib.importTOML ../Cargo.toml;
in
rustPlatform.buildRustPackage {
  pname = "smooth";
  inherit (manifest.workspace.package) version;

  # Only what the build reads, so that a change in the documentation does not build everything again.
  src = lib.fileset.toSource {
    inherit root;
    fileset = lib.fileset.unions [
      ../Cargo.toml
      ../Cargo.lock
      ../crates
    ];
  };
  cargoLock.lockFile = ../Cargo.lock;

  # The rest of the workspace is for Windows.
  buildAndTestSubdir = "crates/linux";

  nativeBuildInputs = [
    makeWrapper
    pkg-config
  ];
  buildInputs = [ libxkbcommon ];

  # A font of its own, for systems that have none.
  env.SMOOTH_FONTS = "${inter}/share/fonts";

  postInstall = ''
    mv $out/bin/smooth-linux $out/bin/smooth
    install -Dm644 -t $out/share/licenses/smooth ${../LICENSE}
  '';

  # At the end of PATH: what the system has goes first, so that `wpctl` fits the PipeWire that runs.
  postFixup = ''
    wrapProgram $out/bin/smooth --suffix PATH : ${
      lib.makeBinPath [
        pipewire
        wireplumber
        xdg-utils
      ]
    }
  '';

  meta = {
    description = "Bar, pill, Start and quick settings for Wayland compositors with layer-shell";
    homepage = "https://github.com/SannyGrooves/smooth-linux-";
    license = lib.licenses.gpl3Only;
    mainProgram = "smooth";
    platforms = lib.platforms.linux;
  };
}
