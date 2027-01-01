//! Le compositeur qui porte le bureau, Hyprland ou Kinesis : la crate
//! `hyprdesk-compositeur`, sous le nom que le bureau lui donne. Ce qui
//! distingue les deux mondes y est, et nulle part ailleurs.

pub use hyprdesk_compositeur::*;

/// Vrai sur Kinesis. Pour un texte qui le nomme ; ce que le bureau peut faire
/// se demande à [`Compositeur`] (`actuel().greffons()`…).
pub fn kinesis() -> bool {
    actuel() == Compositeur::Kinesis
}

#[cfg(test)]
mod tests {
    use std::path::{Path, PathBuf};

    /// Ce que seule la crate `hyprdesk-compositeur` écrit : le programme, la
    /// variable de session et le dossier des sockets.
    const RESERVES: [&str; 3] = [
        "Command::new(\"hyprctl\")",
        "(\"HYPRLAND_INSTANCE_SIGNATURE\")",
        "join(\"hypr\").join(",
    ];

    /// Fichiers dispensés, chacun avec sa raison.
    const DISPENSES: [(&str, &str); 4] = [
        ("crates/hyprdesk-compositeur/", "la frontière elle-même"),
        (
            "kapps/kchat/",
            "espace de travail à part, qui dit à LYRA si Hyprland tourne",
        ),
        (
            "src/share.rs",
            "dossier « hypr » d'une archive, pas la session",
        ),
        (
            "src/theme_engine/targets.rs",
            "hyprlock lit ~/.config/hypr chez tous les compositeurs",
        ),
    ];

    fn sources(dir: &Path, out: &mut Vec<PathBuf>) {
        for e in std::fs::read_dir(dir).unwrap().flatten() {
            let p = e.path();
            if p.is_dir() {
                sources(&p, out);
            } else if p.extension().is_some_and(|x| x == "rs") {
                out.push(p);
            }
        }
    }

    /// Un appel direct au compositeur, ailleurs que dans la crate, ne vaudrait
    /// que pour l'un des deux bureaux : il passe par `crate::compositeur`.
    #[test]
    fn la_frontiere_tient() {
        let racine = Path::new(env!("CARGO_MANIFEST_DIR"));
        let mut fichiers = Vec::new();
        for d in ["src", "crates", "kapps"] {
            sources(&racine.join(d), &mut fichiers);
        }
        assert!(fichiers.len() > 300, "sources introuvables");
        let mut fautes = Vec::new();
        for f in fichiers {
            let nom = f.strip_prefix(racine).unwrap().display().to_string();
            if nom == file!() || DISPENSES.iter().any(|(d, _)| nom.starts_with(d)) {
                continue;
            }
            // Sans les blancs : rustfmt coupe où il veut.
            let texte: String = std::fs::read_to_string(&f)
                .unwrap()
                .lines()
                .filter(|l| !l.trim_start().starts_with("//"))
                .flat_map(|l| l.chars().filter(|c| !c.is_whitespace()))
                .collect();
            for r in RESERVES {
                if texte.contains(r) {
                    fautes.push(format!("{nom} : {r}"));
                }
            }
        }
        assert!(
            fautes.is_empty(),
            "à faire passer par la crate hyprdesk-compositeur :\n{}",
            fautes.join("\n")
        );
    }
}
