# hyprdesk on Gentoo

This folder is a package repository (overlay) with `gui-apps/hyprdesk-bin`:
the programs of the release, the same as the Arch, deb and rpm packages;
nothing is compiled. Works with OpenRC (elogind) and systemd, on amd64.

Hyprland 0.57 is no longer in the Gentoo tree; it comes from
[hyproverlay](https://codeberg.org/hyproverlay/hyproverlay):

```bash
eselect repository enable hyproverlay
emaint sync -r hyproverlay
```

Then this repository, from a clone of hyprdesk:

```bash
git clone https://github.com/jacquesh82/hyprdesk /opt/hyprdesk
cat > /etc/portage/repos.conf/hyprdesk.conf <<'CONF'
[hyprdesk]
location = /opt/hyprdesk/packaging/gentoo
auto-sync = no
CONF
echo '*/*::hyproverlay ~amd64' > /etc/portage/package.accept_keywords/hyproverlay
echo '*/*::hyprdesk ~amd64' > /etc/portage/package.accept_keywords/hyprdesk
emerge --ask gui-apps/hyprdesk-bin
```

To update: `git -C /opt/hyprdesk pull`, then `emerge --ask --update
gui-apps/hyprdesk-bin`.

| USE flag | Effect |
| --- | --- |
| `apps` (on) | The applications: HyprFiles, HyprTerm, HyprPerf, HyprStore, HyprNote and HyprCalc |
| `greeter` | greetd, for the hyprdesk login screen: `hyprdesk greeter setup install`, then `hyprdesk greeter setup enable`, as root |

With OpenRC, a session started from a console needs a D-Bus session bus:
`dbus-run-session start-hyprland`. The hyprdesk login screen opens one.
