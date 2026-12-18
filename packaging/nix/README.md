# hyprdesk on NixOS

Hyprland 0.57 is only in **nixos-unstable**: your system has to follow it.

```nix
# flake.nix
inputs.hyprdesk.url = "github:jacquesh82/hyprdesk?dir=packaging/nix";

# in the modules of your system
inputs.hyprdesk.nixosModules.default
{ programs.hyprdesk.enable = true; }
```

The package holds the programs of the release, the same as the Arch, deb and
rpm packages, adapted to `/nix/store`; nothing is compiled. The module adds
Hyprland, the “hyprdesk” session, the portal, the fonts, the lock screen's PAM
service and the programs of `programs.hyprdesk.extraPackages`.

Then start hyprdesk from `hyprland.lua`:

```lua
hl.on("hyprland.start", function()
    hl.exec_cmd("hyprdesk start")
end)
```

## What stays with NixOS

- **Administrator password prompts**: the polkit of NixOS no longer ships the
  helper hyprdesk's agent calls, so the agent cannot check a password there.
  Start another one before hyprdesk, for example `hyprpolkitagent`.
- **Login screen, updates and HyprStore installs**: hyprdesk does not change
  the system; declare them in your configuration.

## Trying it

`nix build .#checks.x86_64-linux.desktop`, from this folder and with KVM,
starts a throwaway NixOS machine, opens the desktop, locks and unlocks it;
the screenshots are in `result/`.
