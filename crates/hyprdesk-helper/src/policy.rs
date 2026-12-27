//! Politique polkit du helper : une action par famille de verbes, reconnue
//! par pkexec à son programme (`exec.path`) et à son premier argument
//! (`exec.argv1`). L'agent montre alors le message de l'action (« … pour
//! ajouter, retirer ou configurer une imprimante ») au lieu de « exécuter un
//! programme en root ». Sans la politique, pkexec reste sur l'action
//! générique : rien ne casse.
//!
//! Générée par `hyprdesk-helper policy --path <chemin>` : le paquet la pose
//! pour `/usr/bin`, la compilation pour `/usr/local/bin`, sous d'autres
//! identifiants et un autre fichier (les deux peuvent coexister).

use crate::Family;
use hyprdesk_i18n::{Lang, tr_in};

pub const VENDOR: &str = "hyprdesk";
pub const VENDOR_URL: &str = "https://github.com/jacquesh82/hyprdesk";
/// Dossier des actions de polkit.
pub const ACTIONS_DIR: &str = "/usr/share/polkit-1/actions";

/// Préfixe des identifiants d'action pour un helper posé en `path`. polkit
/// n'y accepte pas de `_`.
pub fn id_prefix(path: &str) -> &'static str {
    if path == crate::trust::KINESIS {
        "io.github.jacquesh82.kinesis-desktop.helper"
    } else if path.starts_with("/usr/local/") {
        "io.github.jacquesh82.hyprdesk.helper-local"
    } else {
        "io.github.jacquesh82.hyprdesk.helper"
    }
}

/// Nom du fichier de la politique dans [`ACTIONS_DIR`].
pub fn file_name(path: &str) -> String {
    format!("{}.policy", id_prefix(path))
}

/// Chemin acceptable dans la politique : absolu, sans caractère à échapper.
pub fn valid_path(path: &str) -> bool {
    path.starts_with('/')
        && !path.contains("..")
        && path
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "/._-".contains(c))
}

/// Description de l'action (français : langue source).
pub fn description(f: Family) -> &'static str {
    match f {
        Family::Printer => "Gérer les imprimantes",
        Family::Group => "Gérer les groupes d'utilisateurs",
        Family::Cleanup => "Faire le ménage du système",
        Family::Locale => "Ajouter une langue au système",
        Family::UpdatesRule => "Régler le mot de passe des mises à jour",
        Family::Gpu => "Changer le pilote du GPU",
        Family::Updates => "Mettre à jour le système",
        Family::Greeter => "Configurer l'écran de connexion",
        Family::Remote => "Régler la prise en main à distance",
        Family::Cgroup => "Donner ses groupes de processus à la session",
    }
}

/// Message montré par l'agent polkit.
pub fn message(f: Family) -> &'static str {
    match f {
        Family::Printer => {
            "Le mot de passe d'un administrateur est demandé pour ajouter, retirer ou configurer une imprimante."
        }
        Family::Group => {
            "Le mot de passe d'un administrateur est demandé pour modifier les groupes d'utilisateurs."
        }
        Family::Cleanup => {
            "Le mot de passe d'un administrateur est demandé pour vider le cache des paquets ou réduire les journaux du système."
        }
        Family::Locale => {
            "Le mot de passe d'un administrateur est demandé pour générer une langue du système."
        }
        Family::UpdatesRule => {
            "Le mot de passe d'un administrateur est demandé pour régler la demande de mot de passe des mises à jour."
        }
        Family::Gpu => {
            "Le mot de passe d'un administrateur est demandé pour changer le pilote du GPU (machines virtuelles ou calcul)."
        }
        Family::Updates => {
            "Le mot de passe d'un administrateur est demandé pour mettre à jour les paquets du système."
        }
        Family::Greeter => {
            "Le mot de passe d'un administrateur est demandé pour configurer l'écran de connexion (greetd)."
        }
        Family::Remote => {
            "Le mot de passe d'un administrateur est demandé pour régler la prise en main du bureau à distance (RustDesk)."
        }
        Family::Cgroup => {
            "Le mot de passe d'un administrateur est demandé pour donner à cette session la gestion de ses propres groupes de processus."
        }
    }
}

/// Sans mot de passe pour la session active : le geste ne porte que sur le
/// cgroup de l'appelant, vérifié par le helper, et c'est ce que systemd fait
/// de lui-même à chaque connexion. Autorisation gardée quelques minutes (gestes répétés à la suite) ou
/// redemandée à chaque fois (comptes et règles polkit).
fn active(f: Family) -> &'static str {
    match f {
        Family::Printer | Family::Cleanup | Family::Locale | Family::Gpu | Family::Updates => {
            "auth_admin_keep"
        }
        Family::Group | Family::UpdatesRule | Family::Greeter | Family::Remote => "auth_admin",
        Family::Cgroup => "yes",
    }
}

/// La politique pour un helper posé en `path` (déjà vérifié par
/// [`valid_path`]).
pub fn xml(path: &str) -> String {
    let prefix = id_prefix(path);
    let mut s = String::from(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
         <!DOCTYPE policyconfig PUBLIC \"-//freedesktop//DTD PolicyKit Policy Configuration 1.0//EN\"\n \
         \"http://www.freedesktop.org/standards/PolicyKit/1/policyconfig.dtd\">\n\
         <!-- hyprdesk-helper (MLG-507) : généré par « hyprdesk-helper policy », ne pas modifier. -->\n\
         <policyconfig>\n",
    );
    s.push_str(&format!(
        "  <vendor>{VENDOR}</vendor>\n  <vendor_url>{VENDOR_URL}</vendor_url>\n"
    ));
    for f in Family::ALL {
        let (d, m) = (description(f), message(f));
        s.push_str(&format!(
            "  <action id=\"{prefix}.{word}\">\n\
             \x20   <description>{den}</description>\n\
             \x20   <description xml:lang=\"fr\">{d}</description>\n\
             \x20   <message>{men}</message>\n\
             \x20   <message xml:lang=\"fr\">{m}</message>\n\
             \x20   <icon_name>preferences-system</icon_name>\n\
             \x20   <defaults>\n\
             \x20     <allow_any>auth_admin</allow_any>\n\
             \x20     <allow_inactive>auth_admin</allow_inactive>\n\
             \x20     <allow_active>{active}</allow_active>\n\
             \x20   </defaults>\n\
             \x20   <annotate key=\"org.freedesktop.policykit.exec.path\">{path}</annotate>\n\
             \x20   <annotate key=\"org.freedesktop.policykit.exec.argv1\">{word}</annotate>\n\
             \x20 </action>\n",
            word = f.word(),
            den = escape(tr_in(Lang::En, d)),
            d = escape(d),
            men = escape(tr_in(Lang::En, m)),
            m = escape(m),
            active = active(f),
        ));
    }
    s.push_str("</policyconfig>\n");
    s
}

fn escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Une action par famille, sur le bon programme, et chaque texte traduit
    /// (les textes passent par `tr_in`, que le test du catalogue de hyprdesk
    /// ne relève pas : vérifiés ici).
    #[test]
    fn une_action_par_famille() {
        let x = xml("/usr/bin/hyprdesk-helper");
        for f in Family::ALL {
            assert!(x.contains(&format!(
                "<action id=\"io.github.jacquesh82.hyprdesk.helper.{}\">",
                f.word()
            )));
            assert!(x.contains(&format!(
                "<annotate key=\"org.freedesktop.policykit.exec.argv1\">{}</annotate>",
                f.word()
            )));
            for t in [description(f), message(f)] {
                assert!(
                    hyprdesk_i18n::catalog().contains_key(t),
                    "traduction anglaise manquante : {t:?}"
                );
            }
        }
        assert_eq!(
            x.matches("org.freedesktop.policykit.exec.path\">/usr/bin/hyprdesk-helper<")
                .count(),
            Family::ALL.len()
        );
        assert_eq!(
            x.matches("<action ").count(),
            x.matches("</action>").count()
        );
        // Un seul geste sans mot de passe, et jamais hors de la session active.
        assert_eq!(x.matches("<allow_active>yes<").count(), 1);
        assert!(!x.contains("<allow_any>yes<") && !x.contains("<allow_inactive>yes<"));
        let l = xml("/usr/local/bin/hyprdesk-helper");
        assert!(l.contains("io.github.jacquesh82.hyprdesk.helper-local.printer"));
        assert_eq!(
            file_name("/usr/local/bin/hyprdesk-helper"),
            "io.github.jacquesh82.hyprdesk.helper-local.policy"
        );
    }

    #[test]
    fn chemins() {
        assert!(valid_path("/usr/local/bin/hyprdesk-helper"));
        for p in ["bin/x", "/a b", "/a/../x", "/a\"<x>"] {
            assert!(!valid_path(p), "{p:?}");
        }
    }
}
