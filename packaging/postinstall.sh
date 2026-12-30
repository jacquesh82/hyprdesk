#!/bin/sh
# Après installation du paquet hyprdesk (deb, rpm, archlinux).
# Rien n'est activé d'office : chacun ajoute sa ligne de démarrage.
if command -v fc-cache >/dev/null 2>&1; then
    fc-cache -f /usr/share/fonts/hyprdesk >/dev/null 2>&1 || true
fi
# Pile PAM du verrouillage (MLG-153) : le paquet deb la pose lui-même
# (fichier de configuration) ; pour le rpm, commun à Fedora (system-auth) et
# openSUSE (common-auth), elle est choisie ici d'après la distribution,
# jamais écrasée si elle existe déjà.
if [ ! -e /etc/pam.d/hyprdesk-lock ]; then
    pam_src=""
    if [ -f /etc/pam.d/system-auth ]; then
        pam_src=/usr/share/hyprdesk/pam/hyprdesk-lock.system-auth
    elif [ -f /etc/pam.d/common-auth ] && [ -f /etc/pam.d/common-account ]; then
        pam_src=/usr/share/hyprdesk/pam/hyprdesk-lock.common-auth
    fi
    if [ -n "$pam_src" ] && [ -f "$pam_src" ]; then
        install -m0644 "$pam_src" /etc/pam.d/hyprdesk-lock || true
    fi
fi
cat <<'EOF'
Kinesis installé. Deux modes, au choix :
  Dans la session courante : votre session Hyprland et votre gestionnaire de connexion restent.
    hl.exec_cmd("hyprdesk start")   dans hl.on("hyprland.start", …) de hyprland.lua
    hyprdesk snippet                (cette ligne et les autres, à copier)
  Installation complète : la même chose, plus l'écran de connexion Kinesis (greetd requis).
    sudo hyprdesk greeter setup enable
  Mode montré par hyprdesk doctor : hyprdesk config set install_mode hyprland|full
Ou, depuis le dépôt : ./scripts/install.sh --mode full|session fait tout cela
(sous Wayland, sans option : l'assistant d'installation de Kinesis).
Applications, un paquet chacune : KFiles (hyprfiles), KTerm (hyprterm), KPerf (hyprperf),
KStore (hyprstore), KNotes (hyprnote), KCalc (hyprcalc), KDisk (hyprdisk)
Dépendances facultatives (veille, réseau, captures…) : hyprdesk doctor
EOF
exit 0
