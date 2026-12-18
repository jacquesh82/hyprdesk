# hyprdesk pour NixOS : les programmes de la release (les mêmes que les paquets
# Arch, deb et rpm), repris pour /nix/store. Pas de compilation.
{
  lib,
  stdenv,
  fetchurl,
  zstd,
  autoPatchelfHook,
  fontconfig,
  libglvnd,
  libxcrypt,
  libxkbcommon,
  pam,
  vulkan-loader,
  wayland,
  # Les six applications, un paquet chacune depuis la 0.5.2 (MLG-700).
  withApps ? true,
}:

let
  # Empreintes des paquets Arch de la release, tenues par
  # scripts/maj-recettes.sh.
  hashes = {
    hyprdesk = "sha256-TrXvyuRaaQ7BElmzuFumJGJmPB6xlR4MUT6vk4X3ZzA=";
    hyprfiles = "sha256-noasB7dHsBvA5bTTs6kAY9yvF+YzeRy0w/F6ZuhMCL8=";
    hyprterm = "sha256-Vv9Cmud03zpACab59z97M3hBhRPPm4xwim5zoyFYH1I=";
    hyprperf = "sha256-RFhF+UBmP8+2izsR8aa6v7j52iaa+Ty6n+Z1ZGM+MS0=";
    hyprstore = "sha256-cKn4jxd+k/XVduskHRxIsjUHE7JlN++2w7PDKaRWDWI=";
    hyprnote = "sha256-HzoTfdSlFESUhpV73NwWDNm8Nr0ZCTrmgCinZeQ6wVs=";
    hyprcalc = "sha256-4LZYnKOC7GenFDR3nRynIU8QIfkFz6YYb2tkQ+3p5tw=";
  };
  applications = [
    "hyprfiles"
    "hyprterm"
    "hyprperf"
    "hyprstore"
    "hyprnote"
    "hyprcalc"
  ];
in
stdenv.mkDerivation (finalAttrs: {
  pname = "hyprdesk";
  version = "0.5.2";

  srcs = map (
    name:
    fetchurl {
      url = "https://github.com/jacquesh82/hyprdesk/releases/download/v${finalAttrs.version}/${name}-${finalAttrs.version}-1-x86_64.pkg.tar.zst";
      hash = hashes.${name};
    }
  ) ([ "hyprdesk" ] ++ lib.optionals withApps applications);

  nativeBuildInputs = [
    autoPatchelfHook
    zstd
  ];

  # Liées : libgcc et PAM (la glibc vient de stdenv).
  buildInputs = [
    pam
    stdenv.cc.cc.lib
  ];

  # Chargées à l'exécution (dlopen), donc invisibles pour autoPatchelf.
  # libcrypt : changement de mot de passe dans Réglages → Utilisateurs.
  runtimeDependencies = [
    fontconfig.lib
    libglvnd
    libxcrypt
    libxkbcommon
    vulkan-loader
    wayland
  ];

  unpackPhase = ''
    runHook preUnpack
    for archive in $srcs; do
      tar --zstd -xf "$archive" usr
    done
    runHook postUnpack
  '';

  dontConfigure = true;
  dontBuild = true;
  dontStrip = true;

  installPhase = ''
    runHook preInstall
    cp -r usr "$out"
    # Chemins /usr/bin des fichiers texte : activation D-Bus du portail,
    # politique polkit, unité systemd.
    grep -rlI /usr/bin "$out/share" "$out/lib" | while read -r f; do
      substituteInPlace "$f" --replace-quiet /usr/bin "$out/bin"
    done
    runHook postInstall
  '';

  passthru.providedSessions = [ "hyprdesk" ];

  meta = {
    description = "Desktop for Hyprland: bar, dock, launcher, settings, login and lock screens";
    homepage = "https://github.com/jacquesh82/hyprdesk";
    changelog = "https://github.com/jacquesh82/hyprdesk/blob/v${finalAttrs.version}/CHANGELOG.md";
    license = with lib.licenses; [
      gpl3Plus
      ofl
    ];
    sourceProvenance = [ lib.sourceTypes.binaryNativeCode ];
    platforms = [ "x86_64-linux" ];
    mainProgram = "hyprdesk";
  };
})
