# Copyright 2026 hyprdesk contributors
# Distributed under the terms of the GNU General Public License v3 or later

# Programmes de la release (les mêmes que les paquets Arch, deb et rpm), pas de
# compilation. L'archive Arch convient : Gentoo a la même pile PAM system-auth.

EAPI=8

inherit optfeature unpacker xdg

MY_PN="hyprdesk"
MY_URI="https://github.com/jacquesh82/${MY_PN}/releases/download/v${PV}"

DESCRIPTION="Desktop for Hyprland: bar, dock, launcher, settings, login and lock screens"
HOMEPAGE="https://github.com/jacquesh82/hyprdesk"
# Depuis la 0.5.2, chaque application a son paquet (MLG-700) : USE=apps les
# prend toutes les six.
SRC_URI="
	${MY_URI}/${MY_PN}-${PV}-1-x86_64.pkg.tar.zst
	apps? (
		${MY_URI}/hyprfiles-${PV}-1-x86_64.pkg.tar.zst
		${MY_URI}/hyprterm-${PV}-1-x86_64.pkg.tar.zst
		${MY_URI}/hyprperf-${PV}-1-x86_64.pkg.tar.zst
		${MY_URI}/hyprstore-${PV}-1-x86_64.pkg.tar.zst
		${MY_URI}/hyprnote-${PV}-1-x86_64.pkg.tar.zst
		${MY_URI}/hyprcalc-${PV}-1-x86_64.pkg.tar.zst
	)
"
S="${WORKDIR}"

LICENSE="GPL-3+ OFL-1.1"
SLOT="0"
KEYWORDS="-* ~amd64"
IUSE="+apps greeter"
RESTRICT="mirror strip"

# Hyprland 0.57 n'est plus dans l'arbre de Gentoo : il vient de hyproverlay.
# dbus-session : son lanceur ouvre un bus de session quand il n'y en a pas
# (OpenRC) ; sans bus, ni notifications, ni zone d'icônes, ni portail.
# Liées : glibc, libgcc, PAM ; chargées à l'exécution : Wayland, xkbcommon,
# Vulkan, EGL.
RDEPEND="
	>=gui-wm/hyprland-0.57[dbus-session(-)]
	media-libs/fontconfig
	media-libs/libglvnd
	media-libs/vulkan-loader
	>=sys-libs/glibc-2.39
	sys-libs/pam
	dev-libs/wayland
	x11-libs/libxkbcommon
	x11-misc/xdg-utils
	|| ( sys-auth/elogind sys-apps/systemd )
	greeter? ( gui-libs/greetd )
"
BDEPEND="$(unpacker_src_uri_depends)"

QA_PREBUILT="usr/bin/*"

src_prepare() {
	default
	sed -i "s|^Exec=|Exec=/usr/libexec/hyprland-dbus-run-session-if-needed |" \
		usr/share/wayland-sessions/hyprdesk.desktop || die
}

src_install() {
	insinto /
	doins -r usr etc
	local b
	for b in usr/bin/*; do
		[[ -L ${b} ]] || fperms 0755 "/${b}"
	done
}

pkg_postinst() {
	xdg_pkg_postinst
	fc-cache -f "${EROOT}/usr/share/fonts/hyprdesk" >/dev/null 2>&1

	elog "Start hyprdesk from hyprland.lua, in hl.on(\"hyprland.start\", ...):"
	elog "    hl.exec_cmd(\"hyprdesk start\")"
	elog "\"hyprdesk snippet\" prints this line and the others, \"hyprdesk doctor\""
	elog "tells what is missing."
	if ! has_version sys-apps/systemd; then
		elog "From a console, start the session with a D-Bus session bus:"
		elog "    dbus-run-session start-hyprland"
	fi
	if use greeter; then
		elog "Login screen: hyprdesk greeter setup enable (as root)."
	fi

	optfeature "idle and automatic lock" gui-apps/hypridle
	optfeature "copy and paste" gui-apps/wl-clipboard
	optfeature "notifications from screenshots and battery" x11-libs/libnotify
	optfeature "network settings" net-misc/networkmanager
	optfeature "power profiles" sys-power/power-profiles-daemon
	optfeature "screen sharing" gui-libs/xdg-desktop-portal-hyprland
	optfeature "file dialogs of other applications" sys-apps/xdg-desktop-portal-gtk
	optfeature "screenshots" gui-apps/hyprshot
	optfeature "removable drives" sys-fs/udisks
	optfeature "video wallpapers" media-video/ffmpeg
	optfeature "backups" app-backup/restic
}
