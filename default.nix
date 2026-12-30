{
  pkgs ? import <nixpkgs> { },
}:
let
  inherit (pkgs) lib;
  manifest = lib.importJSON ./package.json;
  nodeLibs = lib.makeLibraryPath [
    pkgs.stdenv.cc.cc.lib
    pkgs.xz
  ];
in
pkgs.rustPlatform.buildRustPackage {
  pname = manifest.name;
  inherit (manifest) version;

  # Keep checkout metadata, local builds and dependency caches out of the store.
  src = lib.fileset.toSource {
    root = ./.;
    fileset = lib.fileset.unions [
      ./frontend
      ./tsconfig.json
      ./package.json
      ./package-lock.json
      ./crates/gliscor-core/Cargo.toml
      ./crates/gliscor-core/src
      ./src-tauri/src
      ./src-tauri/tests
      ./tests-web/swipes.json
      ./src-tauri/build.rs
      ./src-tauri/Cargo.toml
      ./src-tauri/Cargo.lock
      ./src-tauri/tauri.conf.json
      ./src-tauri/tauri.linux.conf.json
      ./LICENSE
      ./THIRD-PARTY-NOTICES.txt
    ];
  };

  cargoRoot = "src-tauri";
  buildAndTestSubdir = "src-tauri";
  cargoLock.lockFile = ./src-tauri/Cargo.lock;
  buildFeatures = [ "tauri/custom-protocol" ];
  npmDeps = pkgs.importNpmLock { npmRoot = ./.; };
  npmFlags = [ "--ignore-scripts" ];

  nativeBuildInputs = with pkgs; [
    nodejs_24
    importNpmLock.npmConfigHook
    pkg-config
    wrapGAppsHook3
    copyDesktopItems
  ];
  buildInputs = with pkgs; [
    gtk3
    webkitgtk_4_1
    openssl
    glib-networking
  ];

  preBuild = ''
    # Vite and the icon generator load native Node modules during the build.
    (
      export LD_LIBRARY_PATH="${nodeLibs}"
      npm run tauri -- icon frontend/mark.svg
      npm run build
    )
  '';

  desktopItems = [
    (pkgs.makeDesktopItem {
      name = "gliscor";
      desktopName = "Gliscor Preview";
      comment = "Compare simulated touchpad swipes";
      exec = "gliscor";
      icon = "gliscor";
      categories = [ "Utility" ];
    })
  ];
  postInstall = ''
    install -Dm644 frontend/mark.svg "$out/share/icons/hicolor/scalable/apps/gliscor.svg"
    install -Dm644 -t "$out/share/doc/gliscor" LICENSE THIRD-PARTY-NOTICES.txt
  '';

  meta = {
    description = "Simulate touchpad swipes in Gliscor Preview";
    mainProgram = "gliscor";
    platforms = [ "x86_64-linux" ];
    license = lib.licenses.unfree;
  };
}
