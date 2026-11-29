//! Touches de modification tenues (MLG-412) : ⌘ Super, ⌥ Alt, ⌃ Ctrl, ⇧ Maj.
//!
//! Sous Hyprland, l'état des modificateurs n'est envoyé qu'à la surface qui
//! a le clavier ; une surface sans clavier (un coin actif) ne le reçoit
//! jamais. Hyprland 0.57 le donne en revanche à la demande : `hl.is_key_down`
//! de son API Lua dit si une touche est enfoncée sur l'un des claviers
//! (relevé du périphérique, sans raccourci). Le cœur lit donc l'état à la
//! volée, au moment où il sert, par `/repl` sur la socket de Hyprland :
//! aucun raccourci posé, aucun raccourci de l'utilisateur consommé ni
//! modifié, aucun processus lancé à chaque appui.
//!
//! `hyprctl devices` ne donne que le verrouillage des majuscules et du pavé
//! numérique ; un Hyprland sans `hl.is_key_down` répond « ? » et l'état est
//! inconnu ([`held`] rend `None`) : à l'appelant de le dire.

use hyprpanel_core::ipc;

/// Une touche de modification.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Modifier {
    Super,
    Alt,
    Ctrl,
    Shift,
}

impl Modifier {
    pub const ALL: [Modifier; 4] = [
        Modifier::Super,
        Modifier::Alt,
        Modifier::Ctrl,
        Modifier::Shift,
    ];

    /// Nom de réglage (`super`, `alt`, `ctrl`, `shift`).
    pub fn key(self) -> &'static str {
        match self {
            Modifier::Super => "super",
            Modifier::Alt => "alt",
            Modifier::Ctrl => "ctrl",
            Modifier::Shift => "shift",
        }
    }

    /// D'après son nom de réglage ; `none` et l'inconnu : aucun.
    pub fn parse(s: &str) -> Option<Modifier> {
        Modifier::ALL
            .into_iter()
            .find(|m| m.key() == s.trim().to_ascii_lowercase())
    }

    /// Les touches qui la portent (gauche et droite).
    pub fn keysyms(self) -> [&'static str; 2] {
        match self {
            Modifier::Super => ["Super_L", "Super_R"],
            Modifier::Alt => ["Alt_L", "Alt_R"],
            Modifier::Ctrl => ["Control_L", "Control_R"],
            Modifier::Shift => ["Shift_L", "Shift_R"],
        }
    }

    /// Libellé (Réglages), avec le symbole de macOS.
    pub fn label(self) -> &'static str {
        match self {
            Modifier::Super => "⌘ Super",
            Modifier::Alt => "⌥ Alt",
            Modifier::Ctrl => "⌃ Ctrl",
            Modifier::Shift => "⇧ Maj",
        }
    }

    fn bit(self) -> u8 {
        match self {
            Modifier::Super => 1,
            Modifier::Alt => 2,
            Modifier::Ctrl => 4,
            Modifier::Shift => 8,
        }
    }
}

/// Touches de modification enfoncées à un instant.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Held(u8);

impl Held {
    pub fn of(mods: &[Modifier]) -> Held {
        Held(mods.iter().fold(0, |b, m| b | m.bit()))
    }

    pub fn contains(self, m: Modifier) -> bool {
        self.0 & m.bit() != 0
    }

    pub fn is_empty(self) -> bool {
        self.0 == 0
    }
}

/// Expression Lua qui rend les modificateurs enfoncés, séparés par des
/// espaces (`"super ctrl"`, `""` si aucun), ou `"?"` sans `hl.is_key_down`.
pub fn query_lua() -> String {
    let mods: Vec<String> = Modifier::ALL
        .iter()
        .map(|m| {
            let [l, r] = m.keysyms();
            format!("{{\"{}\",\"{l}\",\"{r}\"}}", m.key())
        })
        .collect();
    format!(
        "(function() local k = hl.is_key_down if type(k) ~= \"function\" then return \"?\" end \
         local t = {{}} for _, m in ipairs({{{}}}) do \
         if k(m[2]) == true or k(m[3]) == true then t[#t + 1] = m[1] end end \
         return table.concat(t, \" \") end)()",
        mods.join(",")
    )
}

/// Lit la réponse de [`query_lua`] ; `None` : état inconnu (pas de
/// `hl.is_key_down`, erreur Lua, réponse inattendue).
pub fn parse(reply: &str) -> Option<Held> {
    let reply = reply.trim();
    if reply == "?" || reply.starts_with("error") {
        return None;
    }
    let mut mods = Vec::new();
    for word in reply.split_whitespace() {
        mods.push(Modifier::parse(word)?);
    }
    Some(Held::of(&mods))
}

/// Modificateurs enfoncés en ce moment, demandés à Hyprland (appel
/// bloquant, court : à lancer hors du fil de l'interface). `None` : inconnu.
pub fn held() -> Option<Held> {
    parse(&ipc::repl(&query_lua()).ok()?)
}

/// Hyprland sait-il dire l'état des touches (`hl.is_key_down`) ? `None` :
/// Hyprland injoignable.
pub fn available() -> Option<bool> {
    let reply = ipc::repl("tostring(type(hl.is_key_down) == \"function\")").ok()?;
    Some(reply.trim() == "true")
}

/// Une action qui demande `required` peut-elle partir avec `held` ? Sans
/// modificateur demandé, toujours ; avec, seulement s'il est enfoncé (un
/// état inconnu ne suffit pas : mieux vaut un coin muet qu'un coin qui part
/// sans la touche voulue).
pub fn allows(required: Option<Modifier>, held: Option<Held>) -> bool {
    match required {
        None => true,
        Some(m) => held.is_some_and(|h| h.contains(m)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn noms_de_reglage() {
        for m in Modifier::ALL {
            assert_eq!(Modifier::parse(m.key()), Some(m));
        }
        assert_eq!(Modifier::parse(" CTRL "), Some(Modifier::Ctrl));
        assert_eq!(Modifier::parse("none"), None);
        assert_eq!(Modifier::parse(""), None);
        assert_eq!(Modifier::parse("meta"), None);
    }

    #[test]
    fn etat_des_modificateurs() {
        let h = Held::of(&[Modifier::Super, Modifier::Shift]);
        assert!(h.contains(Modifier::Super) && h.contains(Modifier::Shift));
        assert!(!h.contains(Modifier::Alt) && !h.contains(Modifier::Ctrl));
        assert!(Held::default().is_empty());
        assert!(!h.is_empty());
    }

    #[test]
    fn lecture_de_la_reponse() {
        assert_eq!(parse(""), Some(Held::default()));
        assert_eq!(parse("\n"), Some(Held::default()));
        assert_eq!(parse("ctrl"), Some(Held::of(&[Modifier::Ctrl])));
        assert_eq!(
            parse("super alt ctrl shift"),
            Some(Held::of(&Modifier::ALL))
        );
        // Hyprland sans `hl.is_key_down`, erreur Lua, réponse étrangère.
        assert_eq!(parse("?"), None);
        assert_eq!(parse("error: [string \"…\"]:1: attempt to call"), None);
        assert_eq!(parse("super hyper"), None);
    }

    #[test]
    fn la_requete_couvre_les_deux_touches_de_chaque_modificateur() {
        let lua = query_lua();
        for m in Modifier::ALL {
            let [l, r] = m.keysyms();
            assert!(lua.contains(&format!("{{\"{}\",\"{l}\",\"{r}\"}}", m.key())));
        }
        assert!(lua.contains("hl.is_key_down"));
        assert!(lua.contains("return \"?\""));
        // Une expression (pour `/repl`), sans raccourci posé.
        assert!(lua.starts_with("(function()") && lua.ends_with(")()"));
        assert!(!lua.contains("hl.bind"));
    }

    #[test]
    fn coin_avec_et_sans_modificateur() {
        let ctrl = Some(Held::of(&[Modifier::Ctrl]));
        // Sans modificateur : le comportement ne change pas.
        assert!(allows(None, None));
        assert!(allows(None, Some(Held::default())));
        assert!(allows(None, ctrl));
        // Avec : seulement la touche voulue, enfoncée.
        assert!(allows(Some(Modifier::Ctrl), ctrl));
        assert!(!allows(Some(Modifier::Super), ctrl));
        assert!(!allows(Some(Modifier::Ctrl), Some(Held::default())));
        // État inconnu : le coin ne part pas.
        assert!(!allows(Some(Modifier::Ctrl), None));
    }
}
