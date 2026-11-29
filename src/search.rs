//! Recherche floue du lanceur (MLG-7) : les lettres tapées doivent
//! apparaître dans l'ordre (« ffx » trouve Firefox), sans tenir compte de la
//! casse ni des accents ; un début de mot, des lettres consécutives et un
//! nom court passent devant.

/// Minuscule sans accent (é → e, ç → c…).
pub fn fold(c: char) -> char {
    let c = c.to_lowercase().next().unwrap_or(c);
    match c {
        'à' | 'á' | 'â' | 'ä' | 'ã' | 'å' => 'a',
        'ç' => 'c',
        'é' | 'è' | 'ê' | 'ë' => 'e',
        'í' | 'ì' | 'î' | 'ï' => 'i',
        'ñ' => 'n',
        'ó' | 'ò' | 'ô' | 'ö' | 'õ' => 'o',
        'ú' | 'ù' | 'û' | 'ü' => 'u',
        'ý' | 'ÿ' => 'y',
        c => c,
    }
}

/// Score de `query` dans `text` (plus haut : meilleur), `None` si les
/// lettres n'y sont pas dans l'ordre. Les espaces de la requête sont ignorés.
pub fn score(query: &str, text: &str) -> Option<i32> {
    let q: Vec<char> = query
        .chars()
        .filter(|c| !c.is_whitespace())
        .map(fold)
        .collect();
    if q.is_empty() {
        return Some(0);
    }
    let t: Vec<char> = text.chars().map(fold).collect();
    let mut s = 0;
    let mut qi = 0;
    let mut prev: Option<usize> = None;
    for (i, &c) in t.iter().enumerate() {
        if qi == q.len() {
            break;
        }
        if c != q[qi] {
            continue;
        }
        let word_start = i == 0 || !t[i - 1].is_alphanumeric();
        s += 10;
        if word_start {
            s += 15;
        }
        if i == 0 {
            s += 10;
        }
        match prev {
            Some(p) if p + 1 == i => s += 12,
            Some(p) => s -= ((i - p - 1) as i32).min(8),
            None => s -= (i as i32).min(10),
        }
        prev = Some(i);
        qi += 1;
    }
    if qi < q.len() {
        return None;
    }
    // À score égal, le nom le plus court (le plus proche de la requête).
    Some(s - (t.len() as i32 / 4))
}

/// Indices de `names` correspondant à `query`, du meilleur au moins bon
/// (ordre alphabétique sans requête), au plus `limit`.
#[cfg_attr(not(test), allow(dead_code))]
pub fn rank(query: &str, names: &[&str], limit: usize) -> Vec<usize> {
    rank_with(query, names, &[], limit)
}

/// Comme `rank`, avec un bonus d'usage par nom (`bonus[i]`, 0 si absent) :
/// sans requête, les plus lancées d'abord, puis l'ordre alphabétique.
pub fn rank_with(query: &str, names: &[&str], bonus: &[i32], limit: usize) -> Vec<usize> {
    let b = |i: usize| bonus.get(i).copied().unwrap_or(0);
    let mut hits: Vec<(i32, usize)> = names
        .iter()
        .enumerate()
        .filter_map(|(i, n)| score(query, n).map(|s| (s + b(i), i)))
        .collect();
    if query.trim().is_empty() {
        hits.sort_by(|a, x| {
            let fa: String = names[a.1].chars().map(fold).collect();
            let fb: String = names[x.1].chars().map(fold).collect();
            b(x.1).cmp(&b(a.1)).then(fa.cmp(&fb))
        });
    } else {
        hits.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
    }
    hits.into_iter().take(limit).map(|(_, i)| i).collect()
}

/// Champ d'une entrée `.desktop` qui a trouvé une application (MLG-443).
/// L'ordre est celui des poids : le nom d'abord, l'identifiant en dernier.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Field {
    Name,
    /// `GenericName` localisé (« Gestionnaire de fichiers »).
    Generic,
    /// Un mot de `Keywords` localisé.
    Keyword,
    /// Le programme de `Exec` (`hyprdesk-scout`).
    Program,
    /// L'identifiant du `.desktop` (`io.github.jacquesh82.HyprFiles`).
    Id,
}

impl Field {
    /// Ce qu'un champ autre que le nom cède au classement : un nom trouvé
    /// passe devant le même mot trouvé ailleurs.
    pub fn penalty(self) -> i32 {
        match self {
            Field::Name => 0,
            Field::Generic => 40,
            Field::Keyword => 45,
            Field::Program => 50,
            Field::Id => 55,
        }
    }
}

/// Ce qu'on compare d'une application : son nom, puis ses autres champs.
#[derive(Debug, Clone, Copy, Default)]
pub struct AppFields<'a> {
    pub name: &'a str,
    pub generic: Option<&'a str>,
    pub keywords: &'a [String],
    pub program: Option<&'a str>,
    pub id: &'a str,
}

/// Mots d'un texte, sans casse ni accent, coupés à tout ce qui n'est ni
/// lettre ni chiffre (« io.github.x.HyprFiles » → io, github, x, hyprfiles).
fn words_of(text: &str) -> Vec<String> {
    text.chars()
        .map(fold)
        .collect::<String>()
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(String::from)
        .collect()
}

/// Score de `query` dans un champ autre que le nom : chaque mot tapé doit
/// commencer un mot du champ (« scout » trouve `hyprdesk-scout`, « fich »
/// « Gestionnaire de fichiers »), sans quoi des lettres éparses dans une
/// longue liste de mots-clés trouveraient n'importe quoi.
pub fn word_score(query: &str, text: &str) -> Option<i32> {
    let typed = words_of(query);
    if typed.is_empty() {
        return None;
    }
    let have = words_of(text);
    if !typed
        .iter()
        .all(|t| have.iter().any(|w| w.starts_with(t.as_str())))
    {
        return None;
    }
    // Mots dans le désordre : le score flou ne les voit pas, le compte suffit.
    Some(score(query, text).unwrap_or(10 * typed.len() as i32))
}

/// Meilleur champ de `a` pour `query` et son score, poids compris ; à
/// égalité, le champ le plus fort (le nom d'abord).
pub fn best_field(query: &str, a: &AppFields) -> Option<(Field, i32, String)> {
    if query.trim().is_empty() {
        return Some((Field::Name, 0, a.name.to_string()));
    }
    let mut best: Option<(Field, i32, String)> =
        score(query, a.name).map(|s| (Field::Name, s, a.name.to_string()));
    let mut consider = |f: Field, text: &str| {
        if let Some(s) = word_score(query, text).map(|s| s - f.penalty())
            && best.as_ref().is_none_or(|b| s > b.1)
        {
            best = Some((f, s, text.to_string()));
        }
    };
    if let Some(g) = a.generic {
        consider(Field::Generic, g);
    }
    for k in a.keywords {
        consider(Field::Keyword, k);
    }
    if let Some(p) = a.program {
        consider(Field::Program, p);
    }
    consider(Field::Id, a.id);
    best
}

/// Comme `rank_with`, sur tous les champs d'une application (MLG-443) : le
/// nom, puis `GenericName`, `Keywords`, le programme et l'identifiant, à
/// poids moindre. Rend chaque indice avec le champ qui l'a trouvé.
pub fn rank_apps(
    query: &str,
    apps: &[AppFields],
    bonus: &[i32],
    limit: usize,
) -> Vec<(usize, Field)> {
    let b = |i: usize| bonus.get(i).copied().unwrap_or(0);
    if query.trim().is_empty() {
        let names: Vec<&str> = apps.iter().map(|a| a.name).collect();
        return rank_with(query, &names, bonus, limit)
            .into_iter()
            .map(|i| (i, Field::Name))
            .collect();
    }
    let mut hits: Vec<(i32, usize, Field)> = apps
        .iter()
        .enumerate()
        .filter_map(|(i, a)| best_field(query, a).map(|(f, s, _)| (s + b(i), i, f)))
        .collect();
    hits.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
    hits.into_iter()
        .take(limit)
        .map(|(_, i, f)| (i, f))
        .collect()
}

/// Lancements depuis la recherche : `id nombre dernier(unix)` par ligne,
/// dans `$XDG_STATE_HOME/hyprdesk/launches`.
pub fn usage_path() -> std::path::PathBuf {
    crate::layout::state_dir().join("launches")
}

pub type Usage = std::collections::HashMap<String, (u32, u64)>;

pub fn parse_usage(s: &str) -> Usage {
    s.lines()
        .filter_map(|l| {
            let mut it = l.rsplitn(3, ' ');
            let last = it.next()?.parse().ok()?;
            let n = it.next()?.parse().ok()?;
            Some((it.next()?.to_string(), (n, last)))
        })
        .collect()
}

pub fn load_usage() -> Usage {
    parse_usage(&std::fs::read_to_string(usage_path()).unwrap_or_default())
}

/// Note un lancement.
pub fn record_launch(id: &str) {
    let mut u = load_usage();
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let e = u.entry(id.to_string()).or_insert((0, 0));
    e.0 = e.0.saturating_add(1);
    e.1 = now;
    let mut lines: Vec<String> = u.iter().map(|(k, (n, t))| format!("{k} {n} {t}")).collect();
    lines.sort();
    let p = usage_path();
    if let Some(d) = p.parent() {
        let _ = std::fs::create_dir_all(d);
    }
    let _ = std::fs::write(p, lines.join("\n") + "\n");
}

/// Bonus d'usage : la fréquence compte (avec un plafond), la fraîcheur
/// aussi — une application lancée il y a des mois redescend.
pub fn usage_bonus(count: u32, last: u64, now: u64) -> i32 {
    let freq = (8.0 * (1.0 + count as f64).ln()).min(30.0);
    let days = now.saturating_sub(last) as f64 / 86_400.0;
    let fresh = if days < 1.0 {
        1.0
    } else if days < 7.0 {
        0.8
    } else if days < 30.0 {
        0.5
    } else {
        0.25
    };
    (freq * fresh).round() as i32
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lettres_dans_l_ordre() {
        assert!(score("ffx", "Firefox").is_some());
        assert!(score("xff", "Firefox").is_none());
        assert!(score("EDITEUR", "Éditeur de texte").is_some());
        assert!(score("cafe", "Café").is_some());
        assert_eq!(score("", "Tout"), Some(0));
    }

    #[test]
    fn classement() {
        let names = [
            "Visionneuse d'images",
            "Firefox",
            "Fichiers",
            "Thunderbird",
            "LibreOffice Writer",
        ];
        // Début de nom et lettres consécutives devant ; à égalité, le nom le plus court.
        assert_eq!(rank("fi", &names, 2), vec![1, 2]);
        assert_eq!(rank("fire", &names, 1), vec![1]);
        // Début de mot à l'intérieur du nom.
        assert_eq!(rank("writer", &names, 1), vec![4]);
        // Sans requête : ordre alphabétique (accents ignorés), borné.
        assert_eq!(rank("", &names, 2), vec![2, 1]);
        assert!(rank("zzz", &names, 5).is_empty());
    }

    fn app<'a>(
        name: &'a str,
        generic: Option<&'a str>,
        keywords: &'a [String],
        program: Option<&'a str>,
        id: &'a str,
    ) -> AppFields<'a> {
        AppFields {
            name,
            generic,
            keywords,
            program,
            id,
        }
    }

    #[test]
    fn champs_des_applications() {
        let kw_files: Vec<String> = ["scout", "fichiers", "dossiers"].map(String::from).to_vec();
        let kw_scout: Vec<String> = vec!["scout".into()];
        let none: Vec<String> = Vec::new();
        let apps = [
            // 0 : trouvée par un mot-clé et son programme.
            app(
                "HyprFiles",
                Some("Gestionnaire de fichiers"),
                &kw_files,
                Some("hyprdesk-scout"),
                "io.github.jacquesh82.HyprFiles",
            ),
            // 1 : « Scout » dans son nom.
            app("Scout", None, &none, Some("scout-app"), "scout"),
            // 2 : rien que la commande.
            app("Éclaireur", None, &none, Some("scouter"), "org.x.Eclaireur"),
            // 3 : rien que l'identifiant.
            app("Ranger", None, &none, Some("rgr"), "io.scoutsoft.Ranger"),
            // 4 : un mot-clé, sans commande.
            app("Lunette", None, &kw_scout, None, "org.x.Lunette"),
            // 5 : sans rapport.
            app(
                "Firefox",
                Some("Web Browser"),
                &none,
                Some("firefox"),
                "firefox",
            ),
        ];
        let r = rank_apps("scout", &apps, &[], 10);
        let ids: Vec<usize> = r.iter().map(|(i, _)| *i).collect();
        // Le nom d'abord, puis mot-clé, commande, identifiant ; Firefox absent.
        assert_eq!(ids[0], 1);
        assert_eq!(r[0].1, Field::Name);
        let pos = |i: usize| ids.iter().position(|&k| k == i).unwrap();
        assert!(pos(4) < pos(2), "mot-clé avant commande : {r:?}");
        assert!(pos(2) < pos(3), "commande avant identifiant : {r:?}");
        assert!(!ids.contains(&5));
        assert_eq!(r[pos(4)].1, Field::Keyword);
        assert_eq!(r[pos(2)].1, Field::Program);
        assert_eq!(r[pos(3)].1, Field::Id);
        // HyprFiles : par le mot-clé, qui pèse plus que son programme.
        assert_eq!(r[pos(0)].1, Field::Keyword);
        // Nom générique localisé, mots dans le désordre compris.
        let g = best_field("gestionnaire fichiers", &apps[0]).unwrap();
        assert_eq!(
            (g.0, g.2.as_str()),
            (Field::Generic, "Gestionnaire de fichiers")
        );
        assert_eq!(
            best_field("fichiers gestion", &apps[0]).map(|b| b.0),
            Some(Field::Generic)
        );
        // Le nom l'emporte sur ses autres champs quand il trouve aussi.
        assert_eq!(best_field("hypr", &apps[0]).map(|b| b.0), Some(Field::Name));
        // Un autre champ ne trouve qu'en début de mot : pas de lettres éparses.
        assert!(word_score("cot", "hyprdesk-scout").is_none());
        assert!(word_score("sco", "hyprdesk-scout").is_some());
        assert!(best_field("wb", &apps[5]).is_none());
        // Sans requête : l'ordre alphabétique des noms, comme avant.
        let all: Vec<usize> = rank_apps("", &apps, &[], 3).iter().map(|x| x.0).collect();
        assert_eq!(all, vec![2, 5, 0]);
    }

    #[test]
    fn usage_et_classement() {
        let u = parse_usage("firefox.desktop 12 1000\nkitty.desktop 1 1000\nbad line\n");
        assert_eq!(u.get("firefox.desktop"), Some(&(12, 1000)));
        assert_eq!(u.len(), 2);
        let now = 1000 + 3600;
        assert!(usage_bonus(12, 1000, now) > usage_bonus(1, 1000, now));
        assert!(usage_bonus(12, 1000, 1000 + 90 * 86_400) < usage_bonus(12, 1000, now));
        assert!(usage_bonus(10_000, now, now) <= 30);
        // Sans requête : la plus lancée d'abord ; avec requête, le bonus départage.
        let names = ["Alacritty", "Firefox", "Fichiers"];
        assert_eq!(rank_with("", &names, &[0, 20, 0], 3), vec![1, 0, 2]);
        assert_eq!(rank_with("fi", &names, &[0, 0, 20], 3)[0], 2);
    }
}
