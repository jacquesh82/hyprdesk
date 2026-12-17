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
  # HyprNote et HyprCalc (paquet hyprdesk-apps).
  withApps ? true,
}:

stdenv.mkDerivation (finalAttrs: {
  pname = "hyprdesk";
  version = "0.5.1";

  srcs = [
    (fetchurl {
      url = "https://github.com/jacquesh82/hyprdesk/releases/download/v${finalAttrs.version}/hyprdesk-${finalAttrs.version}-1-x86_64.pkg.tar.zst";
      hash = "sha256-Lq5Wzrh3Ue90x2y7XqFpbBO4cROVSwLrtzAbu7ijHG0=";
    })
  ]
  ++ lib.optional withApps (fetchurl {
    url = "https://github.com/jacquesh82/hyprdesk/releases/download/v${finalAttrs.version}/hyprdesk-apps-${finalAttrs.version}-1-x86_64.pkg.tar.zst";
    hash = "sha256-P1BsLUyXnD4mBrEhg1ThorNsedEwIvIQbbjwFk9zqmY=";
  });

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
