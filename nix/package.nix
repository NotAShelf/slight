{
  lib,
  rustPlatform,
  coreutils,
  #
}: let
  manifest = lib.importTOML ../Cargo.toml;
  fs = lib.fileset;
in
  rustPlatform.buildRustPackage {
    pname = manifest.package.name;
    version = manifest.package.version;

    src = fs.toSource {
      root = ../.;
      fileset = fs.unions [
        (fs.fileFilter (file: builtins.any file.hasExt ["rs"]) ../src)
        ../Cargo.lock
        ../Cargo.toml
      ];
    };
    cargoLock.lockFile = ../Cargo.lock;

    postPatch = ''
      substituteInPlace 90-backlight.rules \
        --replace-fail '/bin/chgrp' '${coreutils}/bin/chgrp' \
        --replace-fail '/bin/chmod' '${coreutils}/bin/chmod'
    '';

    postInstall = ''
      install -Dm444 90-backlight.rules -t $out/etc/udev/rules.d
    '';

    meta = {
      inherit (manifest.package) description homepage;
      license = lib.licenses.mit;
      maintainers = [lib.maintainers.NotAShelf];
      platforms = ["x86_64-linux" "aarch64-linux"];
      mainProgram = "slight";
    };
  }
