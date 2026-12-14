//! Bureau à distance (MLG-607) : RustDesk, serveur de prise en main qui
//! passe par le portail RemoteDesktop de hyprdesk (MLG-429 : carte
//! d'accord, clavier et pointeur virtuels, module de barre « Arrêter »).
//!
//! Mesures (RustDesk 1.5.5, `design-plans/bureau-distant/ESSAI.md`) :
//! - `rustdesk.service` (root, `--service`) lance `rustdesk --server` sous
//!   le compte de la session ; `systemctl enable --now` / `disable --now`
//!   l'allument et l'éteignent ;
//! - `rustdesk --option <clé> <valeur>` exige root ; il écrit la
//!   configuration de root et celle de l'utilisateur, appliquée à chaud
//!   (`direct-server Y` : 21118/tcp écoute aussitôt) ;
//! - `rustdesk --password <mot>` (root) pose le mot de passe permanent ;
//!   vide, il l'efface ;
//! - serveurs d'ID et de relais pointés sur la machine elle-même : plus
//!   aucune connexion sortante, seule l'IP directe du réseau local reste.
//!
//! Ce module dit ce qui est réglé ; le helper l'exécute (`plan`), hyprdesk
//! le relit (`crate::rustdesk` du bureau).

use hyprdesk_i18n::tr;

/// Le programme et son service.
pub const PROGRAM: &str = "rustdesk";
pub const SERVICE: &str = "rustdesk.service";
/// Port de l'IP directe (`direct-access-port`, valeur de RustDesk).
pub const PORT: u16 = 21118;
/// Serveurs d'ID et de relais : la machine elle-même (réseau local seul).
pub const LOOPBACK: &str = "127.0.0.1";

/// Options du réseau local seul : IP directe, découverte sur le réseau
/// local, aucun serveur public.
pub const LAN: [(&str, &str); 4] = [
    ("direct-server", "Y"),
    ("enable-lan-discovery", "Y"),
    ("custom-rendezvous-server", LOOPBACK),
    ("relay-server", LOOPBACK),
];

/// Accord d'une connexion entrante (`approve-mode` de RustDesk).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Approve {
    /// Accepter ou refuser à l'écran, sans mot de passe.
    Click,
    /// Mot de passe permanent seul : accès sans surveillance.
    Password,
    /// Mot de passe permanent, puis accord à l'écran.
    #[default]
    PasswordClick,
}

impl Approve {
    pub const ALL: [Approve; 3] = [Approve::Click, Approve::PasswordClick, Approve::Password];

    /// Valeur de `approve-mode`, et mot de la ligne de commande du helper.
    pub fn word(self) -> &'static str {
        match self {
            Approve::Click => "click",
            Approve::Password => "password",
            Approve::PasswordClick => "password-click",
        }
    }

    pub fn from_word(w: &str) -> Option<Approve> {
        Approve::ALL.into_iter().find(|a| a.word() == w)
    }

    /// Un mot de passe permanent est nécessaire.
    pub fn needs_password(self) -> bool {
        self != Approve::Click
    }

    /// Les options RustDesk de ce mode : `approve-mode`, et la méthode de
    /// vérification (mot de passe permanent seul quand il en faut un, le
    /// mot de passe temporaire sinon, jamais utilisé avec `click`).
    pub fn options(self) -> [(&'static str, &'static str); 2] {
        [
            ("approve-mode", self.word()),
            (
                "verification-method",
                if self.needs_password() {
                    "use-permanent-password"
                } else {
                    "use-temporary-password"
                },
            ),
        ]
    }
}

/// Longueurs permises du mot de passe permanent (RustDesk en demande 6 au
/// moins).
pub const PASSWORD_MIN: usize = 6;
pub const PASSWORD_MAX: usize = 128;

/// Mot de passe permanent, lu sur l'entrée du helper (jamais en argument) :
/// vide (effacer) ou de 6 à 128 caractères imprimables, sans blanc autour,
/// jamais en tête un `-` (pris pour une option par `rustdesk`).
pub fn check_password(p: &str) -> Result<(), String> {
    if p.is_empty() {
        return Ok(());
    }
    let n = p.chars().count();
    let ok = (PASSWORD_MIN..=PASSWORD_MAX).contains(&n)
        && p == p.trim()
        && !p.starts_with('-')
        && !p.chars().any(char::is_control);
    if ok {
        Ok(())
    } else {
        Err(
            tr("mot de passe invalide : 6 à 128 caractères, sans blanc autour ni « - » en tête")
                .to_string(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn modes() {
        for a in Approve::ALL {
            assert_eq!(Approve::from_word(a.word()), Some(a));
            assert_eq!(a.options()[0], ("approve-mode", a.word()));
        }
        assert_eq!(Approve::from_word("both"), None);
        assert_eq!(
            Approve::Click.options()[1].1,
            "use-temporary-password",
            "sans mot de passe permanent"
        );
        assert_eq!(Approve::Password.options()[1].1, "use-permanent-password");
        assert!(!Approve::Click.needs_password());
        assert!(Approve::PasswordClick.needs_password());
    }

    #[test]
    fn mot_de_passe() {
        assert!(check_password("").is_ok());
        assert!(check_password("ab12cd").is_ok());
        assert!(check_password("é😀 avec espaces").is_ok());
        for p in [
            "court",
            " espacé ",
            "-option",
            "a\nbcdefg",
            &"x".repeat(129),
        ] {
            assert!(check_password(p).is_err(), "{p:?}");
        }
    }
}
