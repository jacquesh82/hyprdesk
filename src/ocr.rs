//! Texte en direct (MLG-370) : copier le texte d'une capture, comme Live
//! Text de macOS, par tesseract (outil facultatif, appelé en commande).
//!
//! - `hyprdesk capture texte` (CTRL + Impr, menu Capture de la barre) : zone
//!   choisie avec slurp, capturée par grim à l'échelle 2 (tesseract lit mal
//!   les petits caractères d'un écran), lue par tesseract dans les langues du
//!   système (français et anglais par défaut) ;
//! - la notification « Capture enregistrée » propose « Copier le texte ».
//!
//! Le texte va au presse-papiers (wl-copy) ; une bulle en montre le début.
//! tesseract absent : la bulle le dit et propose de l'installer (terminal,
//! gestionnaire de paquets de la distribution), le menu de la barre grise
//! l'entrée, `hyprdesk doctor` le liste. Une langue du système sans ses
//! données (`tesseract-data-fra`) est signalée dans la bulle du résultat.

use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};

/// Langues lues quand le système n'en demande pas d'autres.
pub const DEFAULT_LANGS: &[&str] = &["fra", "eng"];

/// Code de langue de tesseract (ISO 639-2) d'un code ISO 639-1 (`fr`).
pub fn tess_code(iso: &str) -> Option<&'static str> {
    Some(match iso {
        "fr" => "fra",
        "en" => "eng",
        "de" => "deu",
        "es" => "spa",
        "it" => "ita",
        "pt" => "por",
        "nl" => "nld",
        "pl" => "pol",
        "cs" => "ces",
        "sv" => "swe",
        "da" => "dan",
        "nb" | "no" => "nor",
        "fi" => "fin",
        "ru" => "rus",
        "uk" => "ukr",
        "el" => "ell",
        "tr" => "tur",
        "ar" => "ara",
        "he" => "heb",
        "ja" => "jpn",
        "ko" => "kor",
        "zh" => "chi_sim",
        "ca" => "cat",
        "eu" => "eus",
        "br" => "bre",
        "oc" => "oci",
        "ro" => "ron",
        "hu" => "hun",
        _ => return None,
    })
}

/// Langues demandées par le système, dans l'ordre : `LANGUAGE` (liste),
/// `LC_ALL`, `LC_MESSAGES`, `LANG`, puis la langue de l'interface.
/// `C` et `POSIX` ne demandent rien.
pub fn system_langs(env: impl Fn(&str) -> Option<String>, ui: &str) -> Vec<&'static str> {
    let mut out: Vec<&'static str> = Vec::new();
    let mut add = |tag: &str| {
        let iso: String = tag
            .split(['_', '.', '@', '-'])
            .next()
            .unwrap_or("")
            .to_ascii_lowercase();
        if let Some(c) = tess_code(&iso)
            && !out.contains(&c)
        {
            out.push(c);
        }
    };
    if let Some(l) = env("LANGUAGE") {
        l.split(':').for_each(&mut add);
    }
    for v in ["LC_ALL", "LC_MESSAGES", "LANG"] {
        if let Some(l) = env(v) {
            add(&l);
        }
    }
    add(ui);
    out
}

/// Codes de `tesseract --list-langs` (la ligne d'en-tête écartée).
pub fn parse_list_langs(out: &str) -> Vec<String> {
    out.lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with("List of") && !l.contains(' '))
        .map(String::from)
        .collect()
}

/// Langues retenues pour une lecture.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Choice {
    /// Pour `-l` (joints par `+`) ; vide : aucune donnée de langue.
    pub langs: Vec<String>,
    /// Langues du système sans leurs données : à installer.
    pub missing: Vec<&'static str>,
}

/// Langues du système puis par défaut, parmi celles installées ; aucune
/// d'elles : la première installée (hors `osd`, la détection d'orientation).
pub fn choose(system: &[&'static str], available: &[String]) -> Choice {
    let has = |c: &str| available.iter().any(|a| a == c);
    let mut langs: Vec<String> = Vec::new();
    for c in system.iter().chain(DEFAULT_LANGS) {
        if has(c) && !langs.iter().any(|l| l == c) {
            langs.push(c.to_string());
        }
    }
    if langs.is_empty()
        && let Some(first) = available.iter().find(|a| *a != "osd" && *a != "equ")
    {
        langs.push(first.clone());
    }
    let missing = system.iter().copied().filter(|c| !has(c)).collect();
    Choice { langs, missing }
}

/// Arguments de tesseract : l'image, la sortie standard, les langues.
pub fn tesseract_args(image: &Path, langs: &[String]) -> Vec<String> {
    let mut a = vec![image.display().to_string(), "-".into()];
    if !langs.is_empty() {
        a.extend(["-l".into(), langs.join("+")]);
    }
    a
}

/// Texte lu, mis au propre : saut de page final retiré, espaces de fin de
/// ligne retirés, blancs répétés ramenés à une ligne vide.
pub fn clean(raw: &str) -> String {
    let mut out: Vec<&str> = Vec::new();
    for l in raw.lines() {
        let l = l.trim_end_matches(|c: char| c.is_whitespace() || c == '\u{c}');
        if l.is_empty() && out.last().is_none_or(|p| p.is_empty()) {
            continue;
        }
        out.push(l);
    }
    while out.last().is_some_and(|l| l.is_empty()) {
        out.pop();
    }
    out.join("\n")
}

/// Début du texte pour la bulle, qui n'a que deux lignes : un seul
/// paragraphe (lignes jointes, blancs ramenés à une espace), `chars`
/// caractères au plus, « … » quand il y a une suite.
pub fn preview(text: &str, chars: usize) -> String {
    let flat = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if flat.chars().count() <= chars {
        return flat;
    }
    let mut out: String = flat.chars().take(chars).collect();
    out.truncate(out.trim_end().len());
    out.push('…');
    out
}

/// Paquet des données d'une langue, selon le gestionnaire de paquets.
fn data_package(manager: &str, lang: &str) -> String {
    match manager {
        "apt-get" => format!("tesseract-ocr-{}", lang.replace('_', "-")),
        "dnf" => format!("tesseract-langpack-{lang}"),
        _ => format!("tesseract-data-{lang}"),
    }
}

/// Commande d'installation de tesseract et des données des langues, selon
/// la distribution ; gestionnaire inconnu : `None`.
pub fn install_argv(has: impl Fn(&str) -> bool, langs: &[&str]) -> Option<Vec<String>> {
    let manager = manager(has)?;
    let argv: &[&str] = match manager {
        "apt-get" => &["sudo", "apt-get", "install", "tesseract-ocr"],
        "dnf" => &["sudo", "dnf", "install", "tesseract"],
        _ => &["sudo", "pacman", "-S", "--needed", "tesseract"],
    };
    let mut out: Vec<String> = argv.iter().map(|a| a.to_string()).collect();
    out.extend(langs.iter().map(|l| data_package(manager, l)));
    Some(out)
}

/// Gestionnaire de paquets de la distribution.
fn manager(has: impl Fn(&str) -> bool) -> Option<&'static str> {
    ["pacman", "apt-get", "dnf"].into_iter().find(|m| has(m))
}

/// Langues à installer : celles du système, sinon les langues par défaut.
pub fn wanted_data(system: &[&'static str]) -> Vec<&'static str> {
    if system.is_empty() {
        DEFAULT_LANGS.to_vec()
    } else {
        system.to_vec()
    }
}

/// tesseract est installé.
pub fn available() -> bool {
    crate::launch::executable("tesseract")
}

fn system() -> Vec<&'static str> {
    system_langs(|v| std::env::var(v).ok(), crate::i18n::code())
}

/// Langues installées pour tesseract.
fn installed_langs() -> Vec<String> {
    Command::new("tesseract")
        .arg("--list-langs")
        .stderr(Stdio::piped())
        .output()
        .map(|o| {
            // Selon la version, la liste sort sur stdout ou sur stderr.
            let mut s = String::from_utf8_lossy(&o.stdout).into_owned();
            s.push_str(&String::from_utf8_lossy(&o.stderr));
            parse_list_langs(&s)
        })
        .unwrap_or_default()
}

/// Résultat d'une lecture.
pub enum Outcome {
    /// Texte lu (peut-être vide) et langues du système sans données.
    Text(String, Vec<&'static str>),
    /// tesseract absent.
    Missing,
    /// tesseract présent, sans aucune donnée de langue.
    NoData(Vec<&'static str>),
}

/// Lit le texte d'une image.
pub fn recognize(image: &Path) -> std::io::Result<Outcome> {
    if !available() {
        return Ok(Outcome::Missing);
    }
    let sys = system();
    let choice = choose(&sys, &installed_langs());
    if choice.langs.is_empty() {
        return Ok(Outcome::NoData(wanted_data(&sys)));
    }
    let out = Command::new("tesseract")
        .args(tesseract_args(image, &choice.langs))
        .stdin(Stdio::null())
        .stderr(Stdio::piped())
        .output()?;
    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr);
        let last = err.lines().rfind(|l| !l.trim().is_empty()).unwrap_or("");
        return Err(std::io::Error::other(format!(
            "tesseract : {}",
            last.trim()
        )));
    }
    Ok(Outcome::Text(
        clean(&String::from_utf8_lossy(&out.stdout)),
        choice.missing,
    ))
}

/// Met le texte au presse-papiers (wl-copy).
fn copy(text: &str) -> std::io::Result<()> {
    let mut child = Command::new("wl-copy")
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()?;
    if let Some(mut stdin) = child.stdin.take() {
        stdin.write_all(text.as_bytes())?;
    }
    let st = child.wait()?;
    if st.success() {
        Ok(())
    } else {
        Err(std::io::Error::other(format!("wl-copy : {st}")))
    }
}

fn notify(summary: &str, body: &str, icon: &str) {
    let _ = Command::new("notify-send")
        .args(["-a", "hyprdesk", "-i", icon, summary, body])
        .status();
}

/// Note des langues du système sans données (`tesseract-data-fra`).
fn missing_note(missing: &[&str]) -> String {
    missing_note_for(
        manager(crate::launch::executable).unwrap_or("pacman"),
        missing,
    )
}

/// La note pour le gestionnaire de paquets `m` (à part pour les tests : la
/// détection dépend de la machine).
fn missing_note_for(m: &str, missing: &[&str]) -> String {
    let pkgs: Vec<String> = missing.iter().map(|l| data_package(m, l)).collect();
    crate::tr!("À installer pour votre langue : {p}", p = pkgs.join(", "))
}

/// Lit le texte de l'image, le copie et le montre dans une bulle ; tesseract
/// absent ou sans langue : propose de l'installer.
pub fn copy_text_of(image: &Path, config_path: &Path) -> std::io::Result<()> {
    match recognize(image) {
        Ok(Outcome::Missing) => {
            propose_install(config_path, &wanted_data(&system()), false);
            Ok(())
        }
        Ok(Outcome::NoData(langs)) => {
            propose_install(config_path, &langs, true);
            Ok(())
        }
        Ok(Outcome::Text(text, missing)) => {
            // La bulle a deux lignes : le début du texte, puis la langue
            // à installer s'il en manque une (sinon le texte continue).
            let mut body = if text.is_empty() {
                crate::i18n::tr("Aucun texte reconnu dans la zone.").to_string()
            } else if missing.is_empty() {
                preview(&text, 80)
            } else {
                preview(&text, 38)
            };
            if !missing.is_empty() {
                body.push('\n');
                body.push_str(&missing_note(&missing));
            }
            if text.is_empty() {
                notify(
                    crate::i18n::tr("Texte en direct"),
                    &body,
                    "dialog-information",
                );
                return Ok(());
            }
            match copy(&text) {
                Ok(()) => notify(crate::i18n::tr("Texte copié"), &body, "edit-copy"),
                Err(e) => {
                    notify(
                        crate::i18n::tr("Texte lu, non copié (wl-clipboard absent ?)"),
                        &format!("{body}\n\n{e}"),
                        "dialog-warning",
                    );
                    return Err(e);
                }
            }
            Ok(())
        }
        Err(e) => {
            notify(
                crate::i18n::tr("Texte en direct impossible"),
                &e.to_string(),
                "dialog-error",
            );
            Err(e)
        }
    }
}

/// Terminal de l'utilisateur (Réglages → Applications), sinon kitty.
fn terminal(config_path: &Path) -> String {
    crate::config::lua::load_settings_only(config_path)
        .map(|c| c.general.terminal)
        .ok()
        .filter(|t| !t.trim().is_empty())
        .unwrap_or_else(|| "kitty".into())
}

/// Bulle « tesseract absent » (ou sans langue) avec « Installer », qui ouvre
/// la commande de la distribution dans un terminal.
pub fn propose_install(config_path: &Path, langs: &[&str], data_only: bool) {
    let argv = install_argv(crate::launch::executable, langs);
    let summary = if data_only {
        crate::i18n::tr("Texte en direct : aucune langue installée")
    } else {
        crate::i18n::tr("Texte en direct : tesseract n'est pas installé")
    };
    let Some(argv) = argv else {
        notify(
            summary,
            crate::i18n::tr(
                "La lecture du texte demande tesseract et les données de votre langue : installez-les avec le gestionnaire de paquets de la distribution.",
            ),
            "dialog-information",
        );
        return;
    };
    // Les paquets seuls (après `install`, `-S --needed`…) : la commande
    // entière passe sur deux lignes et repousse le bouton hors de la carte.
    let pkgs: Vec<&str> = argv
        .iter()
        .skip_while(|a| !a.starts_with("tesseract"))
        .map(String::as_str)
        .collect();
    let line = crate::tr!("Paquets : {p}", p = pkgs.join(" "));
    let out = Command::new("notify-send")
        .args(["-a", "hyprdesk", "-i", "dialog-information", "-A"])
        .arg(format!("install={}", crate::i18n::tr("Installer")))
        .arg(summary)
        .arg(&line)
        .output();
    let clicked = out.is_ok_and(|o| String::from_utf8_lossy(&o.stdout).trim() == "install");
    if clicked {
        let quoted: Vec<String> = argv.iter().map(|a| crate::launch::sh_quote(a)).collect();
        // Le terminal reste ouvert après l'installation, le temps de lire.
        let script = format!(
            "{}; printf '\\n%s' {}; read -r _",
            quoted.join(" "),
            crate::launch::sh_quote(crate::i18n::tr("Entrée pour fermer"))
        );
        let cmd = crate::launch::in_terminal(
            &terminal(config_path),
            &format!("sh -c {}", crate::launch::sh_quote(&script)),
        );
        let _ = Command::new("setsid")
            .args(["-f", "sh", "-c", &cmd])
            .spawn();
    }
}

/// `hyprdesk capture texte` : zone choisie, puis son texte copié.
pub fn region(config_path: &Path) -> std::io::Result<()> {
    // Une capture déjà en cours : celle-ci est ignorée, sans bruit. CTRL +
    // Impr est lié deux fois (touche multimédia et essentiel, comme Impr) :
    // le second appel s'arrête ici.
    let Ok(lock) = crate::capture::selection_lock() else {
        return Ok(());
    };
    if !available() {
        // Le verrou tenu un instant : le second appel ne double pas la bulle.
        std::thread::sleep(std::time::Duration::from_millis(500));
        drop(lock);
        propose_install(config_path, &wanted_data(&system()), false);
        return Ok(());
    }
    let sel = Command::new("slurp").stderr(Stdio::null()).output()?;
    drop(lock);
    if !sel.status.success() {
        // Zone abandonnée (Échap) : rien à signaler.
        return Ok(());
    }
    let geometry = String::from_utf8_lossy(&sel.stdout).trim().to_string();
    let file = crate::policy::private_runtime_or_unusable()
        .join(format!("hyprdesk-ocr-{}.png", std::process::id()));
    let st = Command::new("grim")
        .args(["-s", "2", "-g", &geometry])
        .arg(&file)
        .status()?;
    if !st.success() {
        let _ = std::fs::remove_file(&file);
        let e = std::io::Error::other(format!("grim : {st}"));
        notify(
            crate::i18n::tr("Texte en direct impossible"),
            &e.to_string(),
            "dialog-error",
        );
        return Err(e);
    }
    let r = copy_text_of(&file, config_path);
    let _ = std::fs::remove_file(&file);
    r
}

#[cfg(test)]
mod tests {
    use super::*;

    fn env<'a>(pairs: &'a [(&'a str, &'a str)]) -> impl Fn(&str) -> Option<String> + 'a {
        move |k| {
            pairs
                .iter()
                .find(|(n, _)| *n == k)
                .map(|(_, v)| v.to_string())
        }
    }

    #[test]
    fn langues_du_systeme() {
        assert_eq!(system_langs(env(&[("LANG", "fr_FR.UTF-8")]), "fr"), ["fra"]);
        assert_eq!(
            system_langs(
                env(&[("LANGUAGE", "de_DE:en_US"), ("LANG", "fr_FR.UTF-8")]),
                "fr"
            ),
            ["deu", "eng", "fra"]
        );
        // C, POSIX et langue inconnue : seule celle de l'interface.
        assert_eq!(system_langs(env(&[("LANG", "C.UTF-8")]), "en"), ["eng"]);
        assert_eq!(
            system_langs(env(&[("LC_ALL", "POSIX")]), "xx"),
            [] as [&str; 0]
        );
        assert_eq!(
            system_langs(env(&[("LC_MESSAGES", "pt_BR.UTF-8")]), "en"),
            ["por", "eng"]
        );
    }

    #[test]
    fn liste_de_tesseract() {
        let out = "List of available languages in \"/usr/share/tessdata/\" (3):\neng\nfra\nosd\n";
        assert_eq!(parse_list_langs(out), ["eng", "fra", "osd"]);
        assert!(parse_list_langs("").is_empty());
    }

    fn avail(l: &[&str]) -> Vec<String> {
        l.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn choix_des_langues() {
        // Système français, tout installé : français puis anglais.
        let c = choose(&["fra"], &avail(&["eng", "fra", "osd"]));
        assert_eq!(c.langs, ["fra", "eng"]);
        assert!(c.missing.is_empty());
        // Français absent (cas de ce poste) : anglais seul, français signalé.
        let c = choose(&["fra"], &avail(&["afr", "eng", "osd", "spa"]));
        assert_eq!(c.langs, ["eng"]);
        assert_eq!(c.missing, ["fra"]);
        // Allemand demandé, français absent : pas de signalement du défaut.
        let c = choose(&["deu"], &avail(&["deu", "eng"]));
        assert_eq!(c.langs, ["deu", "eng"]);
        assert!(c.missing.is_empty());
        // Rien de voulu n'est là : la première installée, hors osd.
        let c = choose(&["fra"], &avail(&["osd", "jpn"]));
        assert_eq!(c.langs, ["jpn"]);
        // Aucune donnée.
        let c = choose(&["fra"], &avail(&["osd"]));
        assert!(c.langs.is_empty());
        assert_eq!(c.missing, ["fra"]);
    }

    #[test]
    fn arguments() {
        let p = Path::new("/run/u/a b.png");
        assert_eq!(
            tesseract_args(p, &avail(&["fra", "eng"])),
            ["/run/u/a b.png", "-", "-l", "fra+eng"]
        );
        assert_eq!(tesseract_args(p, &[]), ["/run/u/a b.png", "-"]);
    }

    #[test]
    fn texte_mis_au_propre() {
        let raw = "\n  Bonjour   \n\n\n\nle monde\t\n\n\u{c}";
        assert_eq!(clean(raw), "  Bonjour\n\nle monde");
        assert_eq!(clean("\u{c}"), "");
        assert_eq!(clean("a\r\nb"), "a\nb");
    }

    #[test]
    fn apercu() {
        // Lignes et paragraphes de tesseract : un seul paragraphe.
        assert_eq!(
            preview("& Brave\n\nWindows\n\nHelp", 110),
            "& Brave Windows Help"
        );
        assert_eq!(preview("abcdef ghij", 7), "abcdef…");
        assert_eq!(preview("abc", 3), "abc");
        assert_eq!(preview("", 10), "");
    }

    #[test]
    fn installation_selon_la_distribution() {
        let only = |p: &'static str| move |x: &str| x == p;
        assert_eq!(
            install_argv(only("pacman"), &["fra", "eng"]).unwrap(),
            [
                "sudo",
                "pacman",
                "-S",
                "--needed",
                "tesseract",
                "tesseract-data-fra",
                "tesseract-data-eng"
            ]
        );
        assert_eq!(
            install_argv(only("apt-get"), &["chi_sim"]).unwrap(),
            [
                "sudo",
                "apt-get",
                "install",
                "tesseract-ocr",
                "tesseract-ocr-chi-sim"
            ]
        );
        assert_eq!(
            install_argv(only("dnf"), &["fra"]).unwrap(),
            [
                "sudo",
                "dnf",
                "install",
                "tesseract",
                "tesseract-langpack-fra"
            ]
        );
        assert!(install_argv(|_| false, &["fra"]).is_none());
        assert_eq!(wanted_data(&[]), DEFAULT_LANGS);
        assert_eq!(wanted_data(&["deu"]), ["deu"]);
    }

    #[test]
    fn note_des_langues_absentes() {
        assert!(missing_note_for("pacman", &["fra"]).contains("tesseract-data-fra"));
        assert!(
            missing_note_for("apt-get", &["fra", "chi_sim"])
                .contains("tesseract-ocr-fra, tesseract-ocr-chi-sim")
        );
        // Sur la machine des tests, le paquet de son gestionnaire.
        let m = manager(crate::launch::executable).unwrap_or("pacman");
        assert!(missing_note(&["fra"]).contains(&data_package(m, "fra")));
    }
}
