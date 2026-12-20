# Essai du paquet et du module dans une machine NixOS jetable :
#   nix build .#checks.x86_64-linux.desktop   (depuis packaging/nix, avec KVM)
# Session ouverte d'office sur Hyprland, bureau demandé ; captures dans result/.
{ self, pkgs }:

pkgs.testers.runNixOSTest {
  name = "hyprdesk-desktop";

  nodes.machine =
    { pkgs, ... }:
    {
      imports = [ self.nixosModules.default ];
      programs.hyprdesk.enable = true;

      users.users.alice = {
        isNormalUser = true;
        password = "alice";
      };

      services.greetd = {
        enable = true;
        settings.default_session = {
          command = "start-hyprland";
          user = "alice";
        };
      };

      systemd.tmpfiles.settings.hyprdesk."/home/alice/.config/hypr/hyprland.lua".L.argument = toString (
        pkgs.writeText "hyprland.lua" ''
          hl.on("hyprland.start", function()
              hl.exec_cmd("hyprdesk start")
          end)
        ''
      );
      systemd.tmpfiles.rules = [
        "d /home/alice/.config 0755 alice users -"
        "d /home/alice/.config/hypr 0755 alice users -"
      ];

      virtualisation = {
        memorySize = 4096;
        cores = 4;
        qemu.options = [ "-vga none -device virtio-vga" ];
      };
    };

  testScript = ''
    import shlex

    def alice(cmd):
        env = "export XDG_RUNTIME_DIR=/run/user/1000 DBUS_SESSION_BUS_ADDRESS=unix:path=/run/user/1000/bus; "
        env += "export HYPRLAND_INSTANCE_SIGNATURE=$(ls /run/user/1000/hypr | head -1); "
        env += "export WAYLAND_DISPLAY=$(basename $(ls /run/user/1000/wayland-?)); "
        return f"su - alice -c {shlex.quote(env + cmd)}"

    machine.wait_for_unit("greetd.service")
    for b in ["hyprdesk", "hyprnote", "hyprperf", "hyprfiles", "hyprterm", "hyprstore"]:
        machine.succeed(f"{b} --version")

    machine.wait_until_succeeds("pgrep -f 'hyprdesk.lua daemon'", timeout=120)
    machine.wait_until_succeeds(alice("hyprctl layers | grep -q 'namespace: hyprdesk-bar'"), timeout=120)
    machine.sleep(10)
    machine.screenshot("assistant")
    machine.send_key("esc")
    machine.succeed(alice("hyprdesk show"))
    machine.sleep(5)
    machine.screenshot("bureau")
    print(machine.succeed(alice("hyprdesk doctor")))

    # Verrouillage : mauvais mot de passe refusé, bon mot de passe accepté.
    machine.succeed(alice("setsid hyprdesk lock >/tmp/lock.log 2>&1 &"))
    machine.wait_until_succeeds("pgrep -x hyprdesk-lock", timeout=30)
    machine.sleep(5)
    machine.send_chars("faux\n")
    machine.sleep(5)
    machine.screenshot("verrou")
    machine.succeed("pgrep -x hyprdesk-lock")
    machine.send_chars("alice\n")
    machine.wait_until_fails("pgrep -x hyprdesk-lock", timeout=30)
  '';
}
