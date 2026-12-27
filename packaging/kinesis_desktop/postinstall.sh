#!/bin/sh
# Après installation du paquet kinesis_desktop (deb, rpm, archlinux).
if command -v fc-cache >/dev/null 2>&1; then
    fc-cache -f /usr/share/fonts/kinesis_desktop >/dev/null 2>&1 || true
fi
# Pile PAM du verrouillage : les paquets deb et Arch la posent eux-mêmes. Le
# rpm sert à Fedora (system-auth) et à openSUSE (common-auth) : choisie ici,
# jamais écrasée si elle existe déjà.
if [ ! -e /etc/pam.d/kinesis_desktop-lock ]; then
    pam_src=""
    if [ -f /etc/pam.d/system-auth ]; then
        pam_src=/usr/share/kinesis_desktop/pam/kinesis_desktop-lock.system-auth
    elif [ -f /etc/pam.d/common-auth ] && [ -f /etc/pam.d/common-account ]; then
        pam_src=/usr/share/kinesis_desktop/pam/kinesis_desktop-lock.common-auth
    fi
    if [ -n "$pam_src" ] && [ -f "$pam_src" ]; then
        install -m0644 "$pam_src" /etc/pam.d/kinesis_desktop-lock || true
    fi
fi
cat <<'EOF'
kinesis_desktop installé. À l'écran de connexion, choisissez la session
« kinesis_desktop » : elle ouvre Kinesis et le bureau. Rien d'autre à régler.
  Écran de connexion du bureau (greetd requis), au choix :
    sudo kinesis_desktop greeter setup enable
Applications, un paquet chacune : hyprfiles hyprterm hyprperf hyprstore hyprnote hyprcalc hyprdisk
Dépendances facultatives (veille, réseau, captures…) : kinesis_desktop doctor
EOF
exit 0
