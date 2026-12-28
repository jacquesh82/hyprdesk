//! Recherche dans les Réglages : l'index des libellés de chaque page (titres
//! de section, champs, textes, onglets), relu dans le source des paquets
//! embarqué à la compilation — il suit donc les pages sans liste à tenir.
//! Un libellé est rattaché à l'onglet dont la fonction l'affiche
//! (`if self.on_subtab(INFO.id, "x") { return self.f(); }`).

use std::sync::LazyLock;

use super::plugins;

/// Source de chaque paquet intégré.
const SOURCES: &[(&str, &str)] = &[
    ("about", include_str!("plugins/about.rs")),
    ("accessibility", include_str!("plugins/accessibility.rs")),
    ("accounts", include_str!("plugins/accounts.rs")),
    ("animations", include_str!("plugins/animations.rs")),
    ("apps", include_str!("plugins/apps.rs")),
    ("apptheme", include_str!("plugins/apptheme.rs")),
    ("assistant", include_str!("plugins/assistant.rs")),
    ("bt", include_str!("plugins/bluetooth.rs")),
    ("autostart", include_str!("plugins/autostart.rs")),
    ("backup", include_str!("plugins/backup.rs")),
    ("backup", include_str!("plugins/backup/tableau.rs")),
    ("backup", include_str!("plugins/backup/restaurer.rs")),
    ("backup", include_str!("plugins/backup/destinations.rs")),
    ("bar", include_str!("plugins/bar.rs")),
    ("colors", include_str!("plugins/colors.rs")),
    // Libellés des curseurs (`crate::colors::FIELDS`).
    ("colors", include_str!("../colors.rs")),
    ("datetime", include_str!("plugins/datetime.rs")),
    ("desktop", include_str!("plugins/desktop.rs")),
    ("desktop", include_str!("plugins/desktop/corners.rs")),
    ("animations", include_str!("plugins/effects.rs")),
    ("energy", include_str!("plugins/energy.rs")),
    ("focus", include_str!("plugins/focus.rs")),
    ("hyprconfig", include_str!("plugins/hyprconfig.rs")),
    ("history", include_str!("plugins/history.rs")),
    ("icons", include_str!("plugins/icons.rs")),
    ("index", include_str!("plugins/index.rs")),
    ("input", include_str!("plugins/input.rs")),
    ("keys", include_str!("plugins/keys.rs")),
    ("language", include_str!("plugins/language.rs")),
    ("dock", include_str!("plugins/dock.rs")),
    ("launcher", include_str!("plugins/launcher.rs")),
    ("launcher", include_str!("plugins/launcher/grid.rs")),
    ("layouts", include_str!("plugins/layouts.rs")),
    ("lock", include_str!("plugins/lock.rs")),
    ("login", include_str!("plugins/login.rs")),
    ("modules", include_str!("plugins/modules.rs")),
    ("modules", include_str!("plugins/panorama/modules.rs")),
    ("network", include_str!("plugins/network.rs")),
    ("notifications", include_str!("plugins/notifications.rs")),
    ("panorama", include_str!("plugins/panorama.rs")),
    ("panorama", include_str!("plugins/panorama/design.rs")),
    ("passwords", include_str!("plugins/passwords.rs")),
    ("performance", include_str!("plugins/performance.rs")),
    ("plugins", include_str!("plugins/plugins.rs")),
    ("printers", include_str!("plugins/printers.rs")),
    ("privacy", include_str!("plugins/privacy.rs")),
    ("screens", include_str!("plugins/screens.rs")),
    ("screensaver", include_str!("plugins/screensaver.rs")),
    ("screentime", include_str!("plugins/screentime.rs")),
    ("share", include_str!("plugins/share.rs")),
    ("remote", include_str!("plugins/remote.rs")),
    ("sound", include_str!("plugins/sound.rs")),
    ("storage", include_str!("plugins/storage.rs")),
    ("terminal", include_str!("plugins/terminal.rs")),
    ("theme", include_str!("plugins/theme.rs")),
    ("users", include_str!("plugins/users.rs")),
    ("wallpaper", include_str!("plugins/wallpaper.rs")),
    ("widgets", include_str!("plugins/widgets.rs")),
    ("workspaces", include_str!("plugins/workspaces.rs")),
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Kind {
    Page,
    Tab,
    Label,
    /// Texte d'aide (long).
    Help,
}

#[derive(Debug, Clone)]
pub struct Entry {
    pub page: &'static str,
    pub tab: Option<&'static str>,
    /// Libellé tel qu'écrit (français) ; traduit à l'affichage.
    pub text: String,
    pub kind: Kind,
    /// Section de la page qui le montre (`self.section("…")` qui le
    /// précède dans la même fonction) : le bloc affiché en résultat.
    pub section: Option<String>,
    /// Section avancée qui le contient (`self.adv("…")`), par son intitulé.
    pub fold: Option<&'static str>,
    /// Place dans le source (fichier, position) : l'ordre du bloc.
    pub at: (usize, usize),
}

impl Entry {
    /// Réglage que la configuration de base masque : page, onglet ou section
    /// avancés (MLG-620).
    pub fn advanced(&self) -> bool {
        self.fold.is_some() || plugins::is_advanced(self.page, self.tab)
    }
}

/// Lit une chaîne Rust à partir du guillemet ouvrant ; rend (texte, fin).
pub(in crate::ui) fn literal(s: &str, start: usize) -> Option<(String, usize)> {
    let b = s.as_bytes();
    if b.get(start) != Some(&b'"') {
        return None;
    }
    let mut out = String::new();
    let mut it = s[start + 1..].char_indices().peekable();
    while let Some((i, c)) = it.next() {
        match c {
            '"' => return Some((out, start + 1 + i + 1)),
            '\\' => match it.next().map(|x| x.1) {
                Some('n') => out.push(' '),
                Some('"') => out.push('"'),
                Some('\\') => out.push('\\'),
                Some('\'') => out.push('\''),
                // Continuation de ligne : les blancs qui suivent disparaissent.
                Some('\n') => {
                    while it.peek().is_some_and(|x| x.1.is_whitespace()) {
                        it.next();
                    }
                }
                Some(o) => out.push(o),
                None => return None,
            },
            _ => out.push(c),
        }
    }
    None
}

/// Appels qui affichent un libellé, donné en premier (ou après un rang, pour
/// les raccourcis).
const PATTERNS: &[&str] = &[
    "text(",
    "field(",
    ".adv(",
    "section(",
    ".label(",
    "panorama_design_slider(",
    "panorama_design_input(",
    "panorama_design_choice(",
];

/// Littéral d'un appel ouvert juste avant `at` : blancs, passage à la ligne,
/// rang et traduction (`crate::i18n::tr(…)`) sont franchis.
fn argument(src: &str, at: usize) -> Option<String> {
    let skip = |at: usize| at + src[at..].len() - src[at..].trim_start().len();
    let mut at = skip(at);
    let digits = src[at..].bytes().take_while(u8::is_ascii_digit).count();
    if digits > 0 && src[at + digits..].starts_with(',') {
        at = skip(at + digits + 1);
    }
    // En deux morceaux : le relevé des traductions y verrait un appel.
    const TR: &str = concat!("crate::i18n::tr", "(");
    if src[at..].starts_with(TR) {
        at = skip(at + TR.len());
    }
    literal(src, at).map(|(t, _)| t)
}

/// Fin du bloc ouvert en `open` (parenthèse, crochet ou accolade) : juste
/// après le signe fermant. Chaînes, caractères et commentaires sont sautés.
fn close_of(s: &str, open: usize) -> usize {
    let b = s.as_bytes();
    let (mut i, mut depth) = (open, 0usize);
    while i < b.len() {
        match b[i] {
            b'"' => {
                i = literal(s, i).map_or(b.len(), |(_, end)| end);
                continue;
            }
            b'/' if b.get(i + 1) == Some(&b'/') => {
                i += s[i..].find('\n').unwrap_or(s.len() - i);
                continue;
            }
            // Caractère ('(', '\'') ; une durée de vie n'a pas d'apostrophe fermante.
            b'\'' => {
                let rest = &b[i + 1..];
                if rest.first() == Some(&b'\\') && rest.get(2) == Some(&b'\'') {
                    i += 4;
                    continue;
                }
                if rest.get(1) == Some(&b'\'') {
                    i += 3;
                    continue;
                }
            }
            b'(' | b'[' | b'{' => depth += 1,
            b')' | b']' | b'}' => {
                depth = depth.saturating_sub(1);
                if depth == 0 {
                    return i + 1;
                }
            }
            _ => {}
        }
        i += 1;
    }
    s.len()
}

/// Où s'affiche un libellé : page, onglet, section avancée.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
struct Place {
    page: &'static str,
    tab: Option<&'static str>,
    fold: Option<&'static str>,
}

/// Une fonction d'un source.
struct Func {
    file: usize,
    name: &'static str,
    start: usize,
    end: usize,
    /// Onglet de son corps quand elle distribue tous les autres.
    rest: Option<&'static str>,
    place: Place,
}

/// Un morceau de source propre à un onglet ou à une section avancée.
enum Zone {
    Tab(&'static str),
    Fold(&'static str),
}

/// Nom écrit à partir de `at`.
fn ident(s: &str, at: usize) -> &str {
    let rest = &s[at..];
    let n = rest
        .find(|c: char| !c.is_alphanumeric() && c != '_')
        .unwrap_or(rest.len());
    &rest[..n]
}

/// Fonctions d'un source, d'une déclaration à la suivante.
fn functions(file: usize, page: &'static str, src: &'static str) -> Vec<Func> {
    let end = src.find("#[cfg(test)]").unwrap_or(src.len());
    let mut out: Vec<Func> = Vec::new();
    for (pos, _) in src[..end].match_indices("fn ") {
        let line = src[..pos].rfind('\n').map_or(0, |i| i + 1);
        let before = src[line..pos].trim();
        let name = ident(src, pos + 3);
        // Déclarations seulement : ni prose, ni type `fn(…)`.
        if name.is_empty()
            || !(before.is_empty() || before.starts_with("pub") || before.ends_with("const"))
        {
            continue;
        }
        if let Some(f) = out.last_mut() {
            f.end = pos;
        }
        out.push(Func {
            file,
            name,
            start: pos,
            end,
            rest: None,
            place: Place {
                page,
                ..Place::default()
            },
        });
    }
    out
}

/// Zones d'un source : branches d'onglet (`if self.on_subtab(INFO.id, "x") {`,
/// `"x" => …`) et sections avancées (`self.adv("…", || …)`), avec les
/// morceaux d'une colonne construite avant d'y être pliée (`|| fine`).
fn zones(page: &str, src: &'static str, funcs: &[Func]) -> Vec<(std::ops::Range<usize>, Zone)> {
    let tabs = plugins::tabs(page);
    let mut out = Vec::new();
    let end = src.find("#[cfg(test)]").unwrap_or(src.len());
    for (t, _) in tabs {
        let cond = format!("on_subtab(INFO.id, \"{t}\") {{");
        for (i, m) in src[..end].match_indices(cond.as_str()) {
            let open = i + m.len() - 1;
            out.push((open..close_of(src, open), Zone::Tab(t)));
        }
        let arm = format!("\"{t}\" => ");
        for (i, m) in src[..end].match_indices(arm.as_str()) {
            let at = i + m.len();
            // Seulement une branche qui affiche : un bloc, ou un appel de vue.
            let open = match src[at..].find(['{', '(', ',', ';']) {
                Some(k) if matches!(src.as_bytes()[at + k], b'{' | b'(') => at + k,
                _ => continue,
            };
            let body = &src[at..close_of(src, open)];
            if body.contains("self.") {
                out.push((at..at + body.len(), Zone::Tab(t)));
            }
        }
    }
    for (i, m) in src[..end].match_indices("self.adv(") {
        let open = i + m.len() - 1;
        let close = close_of(src, open);
        let at = open + 1 + (src[open + 1..].len() - src[open + 1..].trim_start().len());
        let Some((title, after)) = literal(src, at) else {
            continue;
        };
        let title: &'static str = title.leak();
        out.push((open..close, Zone::Fold(title)));
        // `|| fine` ou `fine` : la variable, remplie plus haut dans la fonction.
        let content = src[after..close - 1]
            .trim_start_matches([',', ' ', '\n'])
            .trim_start_matches("||")
            .trim();
        let var = ident(content, 0);
        if var.is_empty() || var != content.trim_end_matches(',').trim() {
            continue;
        }
        let from = funcs
            .iter()
            .rev()
            .find(|f| f.start < i)
            .map_or(0, |f| f.start);
        for lead in [
            format!("let mut {var} = "),
            format!("let {var} = "),
            format!(" {var} = {var}"),
        ] {
            for (k, m) in src[from..i].match_indices(lead.as_str()) {
                let at = from + k + m.len();
                if let Some(o) = src[at..i].find(['(', '[', '{']) {
                    // Les appels enchaînés (`.push(…).push(…)`) suivent.
                    let mut stop = close_of(src, at + o);
                    while let Some(n) = src[stop..i].trim_start().strip_prefix('.') {
                        let Some(p) = n.find('(') else { break };
                        let next = i - n.len() + p;
                        stop = close_of(src, next);
                    }
                    out.push((at..stop.min(i), Zone::Fold(title)));
                }
            }
        }
    }
    // Morceaux de vue nommés (`let surfaces = || …;`) : à la place de leur
    // unique appel dans la fonction.
    let mut named = Vec::new();
    for (i, m) in src[..end].match_indices(" = || ") {
        let Some(lead) = src[..i].rfind("let ") else {
            continue;
        };
        let name = &src[lead + 4..i];
        if name.is_empty() || ident(name, 0) != name {
            continue;
        }
        let at = i + m.len();
        let Some(open) = src[at..end].find(['(', '[', '{']) else {
            continue;
        };
        let body = at..close_of(src, at + open);
        let stop = funcs.iter().find(|f| f.start > i).map_or(end, |f| f.start);
        let call = format!(" {name}()");
        let mut calls = src[body.end..stop].match_indices(call.as_str());
        let (Some((c, _)), None) = (calls.next(), calls.next()) else {
            continue;
        };
        let c = body.end + c + 1;
        for (r, z) in &out {
            if r.contains(&c) {
                named.push((
                    body.clone(),
                    match z {
                        Zone::Tab(t) => Zone::Tab(t),
                        Zone::Fold(t) => Zone::Fold(t),
                    },
                ));
            }
        }
    }
    out.extend(named);
    out
}

/// Place du code écrit en `pos` : la fonction, précisée par ses zones.
fn place_at(zones: &[(std::ops::Range<usize>, Zone)], f: &Func, pos: usize) -> Place {
    let mut p = f.place;
    p.tab = p.tab.or(f.rest);
    for (r, z) in zones {
        if r.contains(&pos) && r.start >= f.start {
            match z {
                Zone::Tab(t) => p.tab = Some(t),
                Zone::Fold(t) => p.fold = Some(t),
            }
        }
    }
    p
}

/// Fonctions et zones de chaque source, chaque fonction à sa place : celle de
/// ses appels, suivis d'une fonction à l'autre. Appelée de plusieurs places,
/// elle garde ce qu'elles ont en commun.
#[allow(clippy::type_complexity)]
fn places() -> (Vec<Vec<(std::ops::Range<usize>, Zone)>>, Vec<Func>) {
    let mut funcs: Vec<Func> = Vec::new();
    let mut all = Vec::new();
    for (file, (page, src)) in SOURCES.iter().enumerate() {
        let mut own = functions(file, page, src);
        let z = zones(page, src, &own);
        // La fonction qui distribue tous les onglets sauf un affiche celui-là.
        let tabs = plugins::tabs(page);
        for f in &mut own {
            let body = &src[f.start..f.end];
            let sent = |t: &str| {
                body.contains(&format!("on_subtab(INFO.id, \"{t}\")"))
                    || z.iter().any(|(r, z)| {
                        f.start <= r.start
                            && r.start < f.end
                            && matches!(z, Zone::Tab(x) if *x == t)
                    })
            };
            let mut left = tabs.iter().filter(|(t, _)| !sent(t));
            if let (Some((t, _)), None) = (left.next(), left.next())
                && tabs.len() > 1
            {
                f.rest = Some(t);
            }
            // `if !self.on_subtab(INFO.id, "x") { return …; }` : la suite.
            if let Some((t, _)) = tabs
                .iter()
                .find(|(t, _)| body.contains(&format!("!self.on_subtab(INFO.id, \"{t}\")")))
            {
                f.rest = Some(t);
            }
        }
        funcs.extend(own);
        all.push(z);
    }
    // Noms déclarés une seule fois : les autres ne se suivent pas.
    let mut count = std::collections::HashMap::<&str, usize>::new();
    for f in &funcs {
        *count.entry(f.name).or_default() += 1;
    }
    let index: std::collections::HashMap<&str, usize> = funcs
        .iter()
        .enumerate()
        .filter(|(_, f)| count[f.name] == 1)
        .map(|(i, f)| (f.name, i))
        .collect();
    // Appels : (appelante, position, appelée).
    let mut calls = Vec::new();
    for (i, f) in funcs.iter().enumerate() {
        let src = SOURCES[f.file].1;
        for (k, m) in src[f.start..f.end].match_indices("self.") {
            let at = f.start + k + m.len();
            let name = ident(src, at);
            if src[at + name.len()..].starts_with('(')
                && let Some(&g) = index.get(name)
                && g != i
            {
                calls.push((i, f.start + k, g));
            }
        }
    }
    // La page Historique : sa vue vit
    // dans le source de Configuration de Hyprland.
    if let Some(&g) = index.get("hyprconfig_history") {
        funcs[g].place.page = "history";
    }
    let common = |a: Option<&'static str>, b: Option<&'static str>| a.filter(|_| a == b);
    // Les chaînes d'appels des pages sont courtes : quelques passes suffisent.
    for _ in 0..8 {
        let mut next: Vec<Option<Place>> = funcs.iter().map(|_| None).collect();
        for &(from, pos, to) in &calls {
            let f = &funcs[from];
            let p = place_at(&all[f.file], f, pos);
            next[to] = Some(match next[to] {
                None => p,
                // Servie à plusieurs pages : celle de son source l'emporte.
                Some(q) if q.page != p.page => {
                    let home = SOURCES[funcs[to].file].0;
                    [q, p]
                        .into_iter()
                        .find(|x| x.page == home)
                        .unwrap_or(Place {
                            page: home,
                            ..Place::default()
                        })
                }
                Some(q) => Place {
                    page: p.page,
                    tab: common(q.tab, p.tab),
                    // Dans deux sections avancées : l'une ou l'autre la montre.
                    fold: p.fold.and(q.fold),
                },
            });
        }
        let mut changed = false;
        for (f, p) in funcs.iter_mut().zip(next) {
            if let Some(p) = p
                && p != f.place
            {
                f.place = p;
                changed = true;
            }
        }
        if !changed {
            break;
        }
    }
    (all, funcs)
}

fn build() -> Vec<Entry> {
    let mut v = Vec::new();
    for info in plugins::BUILTIN {
        v.push(Entry {
            page: info.id,
            tab: None,
            text: info.label.to_string(),
            kind: Kind::Page,
            section: None,
            fold: None,
            at: (0, 0),
        });
        v.push(Entry {
            page: info.id,
            tab: None,
            text: info.summary.to_string(),
            kind: Kind::Help,
            section: None,
            fold: None,
            at: (0, 0),
        });
        for (t, l) in plugins::tabs(info.id) {
            v.push(Entry {
                page: info.id,
                tab: Some(t),
                text: l.to_string(),
                kind: Kind::Tab,
                section: None,
                fold: None,
                at: (0, 0),
            });
        }
    }
    let (all_zones, funcs) = places();
    for (file, (file_page, src)) in SOURCES.iter().enumerate() {
        let own: Vec<&Func> = funcs.iter().filter(|f| f.file == file).collect();
        let at = |pos: usize| -> Place {
            own.iter().rev().find(|f| f.start < pos).map_or(
                Place {
                    page: file_page,
                    ..Place::default()
                },
                |f| place_at(&all_zones[file], f, pos),
            )
        };
        // Les essais ne sont pas des pages.
        let end = src.find("#[cfg(test)]").unwrap_or(src.len());
        // Titres de section : (position, titre).
        let mut sections: Vec<(usize, String)> = Vec::new();
        for (pos, pat) in src[..end].match_indices("section(") {
            if let Some(t) = argument(src, pos + pat.len()) {
                sections.push((pos, t.trim().to_string()));
            }
        }
        sections.sort_by_key(|x| x.0);
        // Section d'un libellé : la dernière ouverte avant lui, dans sa fonction.
        let section_at = |pos: usize| -> Option<String> {
            let f = own
                .iter()
                .rev()
                .find(|f| f.start < pos)
                .map_or(0, |f| f.start);
            sections
                .iter()
                .rev()
                .find(|(p, _)| *p <= pos && *p >= f)
                .map(|x| x.1.clone())
        };
        // Tables de choix et de curseurs : `("id", "Libellé"…)`.
        for (pos, _) in src[..end].match_indices("(\"") {
            let Some((id, after)) = literal(src, pos + 1) else {
                continue;
            };
            let is_id = !id.is_empty()
                && id
                    .chars()
                    .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || "_-.:".contains(c));
            if !is_id || !src[after..].starts_with(", \"") {
                continue;
            }
            let Some((s, _)) = literal(src, after + 2) else {
                continue;
            };
            let s = s.trim().to_string();
            let first_upper = s.chars().next().is_some_and(|c| c.is_uppercase());
            if !first_upper || s.contains('{') || s.chars().count() > 70 {
                continue;
            }
            let Place { page, tab, fold } = at(pos);
            if !v.iter().any(|e: &Entry| e.page == page && e.text == s) {
                v.push(Entry {
                    page,
                    tab,
                    text: s,
                    kind: Kind::Label,
                    section: section_at(pos),
                    fold,
                    at: (file + 1, pos),
                });
            }
        }
        for pat in PATTERNS {
            for (pos, _) in src[..end].match_indices(pat) {
                let Some(s) = argument(src, pos + pat.len()) else {
                    continue;
                };
                let s = s.trim().to_string();
                let letters = s.chars().filter(|c| c.is_alphabetic()).count();
                if letters < 3 || s.contains('{') || s.chars().count() > 260 {
                    continue;
                }
                let Place { page, tab, fold } = at(pos + pat.len() - 1);
                let kind = if s.chars().count() > 70 {
                    Kind::Help
                } else {
                    Kind::Label
                };
                if !v.iter().any(|e: &Entry| e.page == page && e.text == s) {
                    v.push(Entry {
                        page,
                        tab,
                        text: s,
                        kind,
                        section: section_at(pos),
                        fold,
                        at: (file + 1, pos),
                    });
                }
            }
        }
    }
    // Réglages tenus par un registre, absents du source des pages.
    let mut registry = |page: &'static str,
                        tab: Option<&'static str>,
                        section: Option<&'static str>,
                        fold: Option<&'static str>,
                        label: &str| {
        let i = v.len();
        v.push(Entry {
            page,
            tab,
            text: label.to_string(),
            kind: Kind::Label,
            section: section.map(str::to_string),
            fold,
            at: (SOURCES.len() + 1, i),
        });
    };
    // Options de Hyprland.
    for info in plugins::BUILTIN {
        for s in plugins::avance::hypr_sections(info.id) {
            for o in s.paths.iter().filter_map(|p| crate::hyprset::opt(p)) {
                registry(info.id, s.tab, s.title, s.fold, o.label);
            }
        }
    }
    // Effets : ceux d'Animations, puis ceux de Performances.
    for (title, keys) in crate::fx::GROUPS {
        for o in keys.iter().filter_map(|k| crate::fx::opt(k)) {
            let fine = crate::fx::ADVANCED.contains(&o.path().as_str());
            registry(
                "animations",
                Some("effets"),
                Some(title),
                fine.then_some("Réglages fins des effets"),
                o.label,
            );
        }
    }
    for (title, items) in crate::perf::GROUPS {
        for o in items.iter().filter_map(|i| crate::fx::opt(i.path)) {
            registry(
                "performance",
                Some("hyprland"),
                Some(title),
                Some("Effets un par un"),
                o.label,
            );
        }
    }
    // Options des composants (Thème → Composants).
    for tab in plugins::theme::COMPONENT_TABS {
        for sec in tab.sections {
            for fine in [false, true] {
                for k in sec.options(fine) {
                    let Some(o) = crate::design_options::OPTIONS
                        .iter()
                        .find(|o| o.component == sec.component && o.key == k)
                    else {
                        continue;
                    };
                    registry(
                        "theme",
                        Some("composants"),
                        Some(sec.title),
                        fine.then(|| plugins::theme::fine_title(tab.id)),
                        o.label,
                    );
                }
            }
        }
    }
    v
}

static INDEX: LazyLock<Vec<Entry>> = LazyLock::new(build);

/// Onglet qui contient une section avancée.
pub fn fold_tab(page: &str, fold: &str) -> Option<&'static str> {
    INDEX
        .iter()
        .find(|e| e.page == page && e.fold == Some(fold))
        .and_then(|e| e.tab)
}

/// Nombre de réglages de l'index sur les pages affichées (accueil de la
/// disposition « Recherche d'abord », MLG-616).
pub fn total(visible: impl Fn(&str) -> bool) -> usize {
    INDEX
        .iter()
        .filter(|e| e.kind != Kind::Help && propose(e) && visible(e.page))
        .count()
}

/// Ce que l'index trouve se montre-t-il ici ? Il est lu dans les sources, où
/// se trouvent aussi les pages et les greffons sans objet chez ce compositeur.
fn propose(e: &Entry) -> bool {
    use crate::compositeur::Compositeur;
    /// Ce qui trahit un texte, et ce qu'il faut au compositeur pour le montrer.
    const MARQUES: [(&str, plugins::Capacite); 7] = [
        ("Hyprbars", Compositeur::greffons),
        ("hyprpm", Compositeur::greffons),
        ("plugin Hyprland", Compositeur::greffons),
        ("plugin de Hyprland", Compositeur::greffons),
        ("plugins Hyprland", Compositeur::greffons),
        ("hyprland.start", Compositeur::menage),
        ("full|hyprland", Compositeur::menage),
    ];
    plugins::present(e.page)
        && MARQUES
            .iter()
            .all(|(m, sait)| !e.text.contains(m) || sait(crate::compositeur::actuel()))
}

/// Minuscules sans accents, caractère pour caractère (les positions restent alignées).
fn fold(c: char) -> char {
    let c = c.to_lowercase().next().unwrap_or(c);
    match c {
        'à' | 'â' | 'ä' | 'á' | 'ã' => 'a',
        'é' | 'è' | 'ê' | 'ë' => 'e',
        'î' | 'ï' | 'í' => 'i',
        'ô' | 'ö' | 'ó' | 'õ' => 'o',
        'ù' | 'û' | 'ü' | 'ú' => 'u',
        'ç' => 'c',
        'ÿ' => 'y',
        'œ' => 'o',
        'æ' => 'a',
        '’' => '\'',
        o => o,
    }
}

fn terms(query: &str) -> Vec<Vec<char>> {
    query
        .split_whitespace()
        .map(|t| t.chars().map(fold).collect::<Vec<char>>())
        .filter(|t| !t.is_empty())
        .collect()
}

fn contains(hay: &[char], needle: &[char]) -> bool {
    needle.len() <= hay.len() && hay.windows(needle.len()).any(|w| w == needle)
}

/// Le texte contient tous les mots de la recherche (sans accents ni casse).
pub fn matches(text: &str, query: &str) -> bool {
    let t = terms(query);
    if t.is_empty() {
        return false;
    }
    let hay: Vec<char> = text.chars().map(fold).collect();
    t.iter().all(|n| contains(&hay, n))
}

/// Plages (octets) du texte qui correspondent à un mot de la recherche.
pub fn ranges(text: &str, query: &str) -> Vec<(usize, usize)> {
    let t = terms(query);
    let chars: Vec<(usize, char)> = text.char_indices().collect();
    let hay: Vec<char> = chars.iter().map(|x| fold(x.1)).collect();
    let mut marked = vec![false; hay.len()];
    for n in &t {
        if n.len() > hay.len() {
            continue;
        }
        for i in 0..=hay.len() - n.len() {
            if hay[i..i + n.len()] == n[..] {
                marked[i..i + n.len()].iter_mut().for_each(|m| *m = true);
            }
        }
    }
    let mut out = Vec::new();
    let mut i = 0;
    while i < marked.len() {
        if marked[i] {
            let s = i;
            while i < marked.len() && marked[i] {
                i += 1;
            }
            let end = chars.get(i).map(|x| x.0).unwrap_or(text.len());
            out.push((chars[s].0, end));
        } else {
            i += 1;
        }
    }
    out
}

/// Résultats d'une recherche, paquets visibles seulement (`visible(id)`),
/// les plus parlants d'abord : pages, onglets, libellés, aides.
pub fn search(query: &str, visible: impl Fn(&str) -> bool) -> Vec<&'static Entry> {
    if terms(query).is_empty() {
        return Vec::new();
    }
    let mut r: Vec<&'static Entry> = INDEX
        .iter()
        .filter(|e| propose(e) && visible(e.page))
        .filter(|e| matches(&e.text, query) || matches(crate::i18n::tr(&e.text), query))
        .collect();
    let order = |p: &str| {
        plugins::BUILTIN
            .iter()
            .position(|i| i.id == p)
            .unwrap_or(usize::MAX)
    };
    r.sort_by_key(|e| {
        (
            order(e.page),
            e.kind,
            e.tab.is_some(),
            e.text.chars().count(),
        )
    });
    r
}

/// Bloc d'un résultat : les entrées de la même section (même paquet, même
/// onglet), dans l'ordre de la page. Sans section : les voisines proches.
pub fn block(e: &Entry) -> Vec<&'static Entry> {
    let mut v: Vec<&'static Entry> = INDEX
        .iter()
        .filter(|x| {
            x.page == e.page
                && propose(x)
                && x.tab == e.tab
                && x.at.0 == e.at.0
                && matches!(x.kind, Kind::Label | Kind::Help)
                && x.section == e.section
                && x.fold == e.fold
        })
        .collect();
    v.sort_by_key(|x| x.at);
    if (e.section.is_none() && e.fold.is_none()) || e.at.0 == 0 {
        // Pas de section : trois voisines de part et d'autre.
        let i = v.iter().position(|x| std::ptr::eq(*x, e)).unwrap_or(0);
        let lo = i.saturating_sub(3);
        let hi = (i + 4).min(v.len());
        v = v[lo..hi].to_vec();
    }
    v
}

/// Résultats pour le lanceur (`:r`) : [`search`], classés pour une liste
/// courte — les entrées les plus parlantes d'abord (page, onglet, libellé,
/// aide ; le libellé le plus court) — et non groupés par paquet comme au
/// tiroir, qui les montre sous leur en-tête.
pub fn launcher(query: &str, visible: impl Fn(&str) -> bool) -> Vec<&'static Entry> {
    let mut r = search(query, visible);
    r.sort_by_key(|e| (e.kind, e.text.chars().count()));
    r
}

/// Préfixe du lanceur : « :r fond d'écran ».
pub const PREFIX: &str = ":r";
/// Sa forme longue : « :reglages fond d'écran ».
pub const PREFIX_LONG: &str = ":reglages";

/// Mode réglages du lanceur (`:r`, `:reglages`) : la requête sans son
/// préfixe. Il tient seul ou suivi d'une espace — « :rouge » n'est pas ce
/// mode (HIG PAT-13).
pub fn query(q: &str) -> Option<&str> {
    let rest = q.trim_start();
    let rest = rest
        .strip_prefix(PREFIX_LONG)
        .or_else(|| rest.strip_prefix(PREFIX))?;
    (rest.is_empty() || rest.starts_with(' ')).then(|| rest.trim())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recherche_dans_les_reglages() {
        // Libellés relus dans les pages, rattachés à leur onglet.
        let r = search("gamma", |_| true);
        assert!(
            r.iter()
                .any(|e| e.page == "colors" && e.text == "Gamma rouge"),
            "{r:?}"
        );
        let r = search("raccourcis", |_| true);
        assert!(
            r.iter()
                .any(|e| e.page == "keys" && e.tab == Some("hyprdesk"))
        );
        // Ajouter un raccourci (MLG-445) : trouvé depuis la recherche.
        let r = search("ajouter un raccourci", |_| true);
        assert!(
            r.iter()
                .any(|e| e.page == "keys" && e.text == "Ajouter un raccourci"),
            "{r:?}"
        );
        // Sans accents ni casse ; tous les mots.
        assert!(matches("Écran de connexion", "ecran CONNEX"));
        assert!(!matches("Écran de connexion", "ecran wifi"));
        assert_eq!(ranges("Fond d'écran", "ecran"), vec![(7, 13)]);
        assert!(search("   ", |_| true).is_empty());
        // Paquet masqué : absent.
        assert!(
            search("gamma", |p| p != "colors")
                .iter()
                .all(|e| e.page != "colors")
        );
        assert!(INDEX.len() > 300, "{}", INDEX.len());
    }

    /// Le lanceur (`:r`) trouve dans le même index, avec le filtre du tiroir.
    #[test]
    fn prefixe_du_mode_reglages_du_lanceur() {
        assert_eq!(query(":r fond"), Some("fond"));
        assert_eq!(query(":reglages fond d'écran"), Some("fond d'écran"));
        assert_eq!(query(":r"), Some(""));
        assert_eq!(query("  :r   "), Some(""));
        assert_eq!(query(":rouge"), None); // « :rouge » ≠ « :r » seul
        assert_eq!(query("fond"), None);
        assert_eq!(query(":clip x"), None);
        // Le lanceur trouve dans le même index que le tiroir ; sa liste
        // courte met les pages devant : pour « fond d'écran », la page
        // « Fond d'écran » est la première ligne.
        let r = launcher("fond d'écran", |_| true);
        assert_eq!(r[0].kind, Kind::Page, "{r:?}");
        assert!(
            r.iter()
                .any(|e| e.page == "wallpaper" && e.kind == Kind::Page),
            "{r:?}"
        );
        // Sans préfixe ni mots : rien à ouvrir.
        assert!(launcher("   ", |_| true).is_empty());
    }

    /// Un réglage avancé se trouve, avec l'onglet et la section qui le
    /// montrent : ouvrir le résultat les déplie (MLG-620).
    #[test]
    fn avance_trouve_et_situe() {
        let find = |page: &str, text: &str| {
            INDEX
                .iter()
                .find(|e| e.page == page && e.text == text)
                .unwrap_or_else(|| panic!("{page} : « {text} » absent de l'index"))
        };
        for (page, text, tab, fold) in [
            // Écrit dans la section.
            (
                "lock",
                "hyprdesk gère la veille",
                Some("veille"),
                Some("Gestion par hyprdesk et réveil par le volume"),
            ),
            // Dans une fonction appelée par la section.
            (
                "desktop",
                "Une fenêtre prend le focus",
                Some("affichage"),
                Some("Focus, barres de titre et voile du mode verre"),
            ),
            // Dans une colonne construite avant d'être pliée.
            (
                "index",
                "Extensions exclues",
                None,
                Some("Exclusions, ressources, stockage et rescan"),
            ),
            // Fonction d'un autre paquet : la page qui l'affiche.
            ("theme", "Hinting", Some("texte"), Some("Rendu du texte")),
            ("theme", "Taille du texte", Some("texte"), None),
            // Onglet avancé, sans section.
            ("performance", "Rendu de hyprdesk", Some("gpu"), None),
            // Morceau de vue nommé, puis l'intitulé même de la section.
            (
                "theme",
                "Adaptatif",
                Some("transparence"),
                Some("Matériau, opacité et flou de chaque surface"),
            ),
            (
                "animations",
                "Durée des fondus",
                Some("bureau"),
                Some("Durée des fondus"),
            ),
            // De base.
            (
                "lock",
                "Retenir la veille pendant une lecture vidéo",
                Some("veille"),
                None,
            ),
            ("index", "Racines indexées", None, None),
        ] {
            let e = find(page, text);
            assert_eq!((e.tab, e.fold), (tab, fold), "{page} : « {text} »");
        }
        assert!(find("performance", "Rendu de hyprdesk").advanced());
        assert!(find("hyprconfig", "Ajouter un dépôt").advanced());
        assert!(!find("index", "Racines indexées").advanced());
        // Registres : options de Hyprland, effets, composants.
        for (page, fold) in [
            ("windows", "Bordures et espacement : détails"),
            ("animations", "Réglages fins des effets"),
            ("performance", "Effets un par un"),
            ("theme", "Cadrage, retouche et fonds animés"),
        ] {
            assert!(
                INDEX
                    .iter()
                    .any(|e| e.page == page && e.fold == Some(fold) && e.at.0 > SOURCES.len()),
                "{page} : « {fold} » vide"
            );
        }
        // Chaque section nommée par l'index existe dans sa page.
        for e in INDEX.iter() {
            if let Some(f) = e.fold {
                assert!(
                    plugins::adv_hidden(e.page).iter().any(|h| h.id == f),
                    "{} : section « {f} » inconnue ({})",
                    e.page,
                    e.text
                );
            }
        }
    }

    /// Un réglage trouvé vient avec son bloc : la section qui le montre.
    #[test]
    fn bloc_de_contexte() {
        let with = INDEX.iter().filter(|e| e.section.is_some()).count();
        assert!(with > 100, "{with} libellés rattachés à une section");
        let r = search("hauteur", |_| true);
        let e = r
            .iter()
            .find(|e| e.kind == Kind::Label && e.section.is_some())
            .expect("un libellé de section");
        let b = block(e);
        assert!(b.iter().any(|x| std::ptr::eq(*x, *e)));
        assert!(b.iter().all(|x| x.page == e.page && x.section == e.section));
    }
}
