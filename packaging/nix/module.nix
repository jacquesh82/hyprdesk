# Module NixOS de hyprdesk : programs.hyprdesk.enable = true;
# Mode « dans Hyprland » : la session et l'écran de connexion restent ceux de
# la configuration NixOS. Ce que hyprdesk ferait en root ailleurs (écran de
# connexion, mises à jour, HyprStore) se déclare ici dans NixOS.
self:
{
  config,
  lib,
  pkgs,
  ...
}:

let
  cfg = config.programs.hyprdesk;
in
{
  options.programs.hyprdesk = {
    enable = lib.mkEnableOption "hyprdesk, a desktop for Hyprland";
    package = lib.mkOption {
      type = lib.types.package;
      default = self.packages.${pkgs.stdenv.hostPlatform.system}.hyprdesk;
      defaultText = lib.literalExpression "hyprdesk.packages.\${system}.hyprdesk";
      description = "The hyprdesk package to use.";
    };
    extraPackages = lib.mkOption {
      type = lib.types.listOf lib.types.package;
      default = with pkgs; [
        brightnessctl
        glib
        grim
        hypridle
        hyprshot
        libarchive
        libnotify
        slurp
        wl-clipboard
        xdg-user-dirs
      ];
      defaultText = lib.literalMD "idle, copy and paste, notifications, screenshots, trash and archives";
      description = "Programs hyprdesk calls. `hyprdesk doctor` lists the others.";
    };
  };

  config = lib.mkIf cfg.enable {
    assertions = [
      {
        assertion = lib.versionAtLeast config.programs.hyprland.package.version "0.57";
        message = "hyprdesk needs Hyprland 0.57 or newer (nixos-unstable).";
      }
    ];

    programs.hyprland.enable = lib.mkDefault true;

    environment.systemPackages = [ cfg.package ] ++ cfg.extraPackages;
    fonts.packages = [ cfg.package ];

    # Session « hyprdesk » proposée par l'écran de connexion.
    services.displayManager.sessionPackages = [ cfg.package ];

    # Portail : déclaration, activation D-Bus et préférences.
    services.dbus.packages = [ cfg.package ];
    xdg.portal = {
      enable = lib.mkDefault true;
      extraPortals = [
        cfg.package
        pkgs.xdg-desktop-portal-gtk
      ];
      configPackages = [ cfg.package ];
    };

    # Écran de verrouillage : sans cette pile, il retomberait sur « login ».
    security.pam.services.hyprdesk-lock = { };

    security.polkit.enable = true;
  };
}
