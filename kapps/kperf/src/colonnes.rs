//! Largeurs des colonnes de l'onglet Processus. Le nom prend la place qui
//! reste ; les autres colonnes se retaillent par la poignée de leur bord
//! gauche (un double-clic la remet d'origine), comme dans HyprFiles. Les
//! largeurs vivent dans `~/.config/hyprperf/colonnes.json`, à part de
//! `config.json` que le démon hyprdesk réécrit.

use std::collections::BTreeMap;
use std::path::PathBuf;

/// Colonnes retaillables, de gauche à droite (le nom est avant).
pub const CLES: [&str; 8] = [
    "pid",
    "utilisateur",
    "cpu",
    "memoire",
    "disque",
    "gpu",
    "priorite",
    "groupe",
];

const DEFAUT: [f32; 8] = [64.0, 110.0, 60.0, 90.0, 90.0, 60.0, 70.0, 200.0];
const MIN: f32 = 32.0;
const MAX: f32 = 800.0;
/// Largeur gardée au nom quand la fenêtre est étroite : les autres
/// colonnes rétrécissent d'autant, dans leurs proportions.
pub const NOM_MIN: f32 = 120.0;
/// Écart entre deux colonnes : la poignée s'y tient.
pub const ECART: f32 = 8.0;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Largeurs(pub [f32; 8]);

impl Default for Largeurs {
    fn default() -> Self {
        Largeurs(DEFAUT)
    }
}

/// Colonne tenue par sa poignée : sa largeur suit le pointeur.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Saisie {
    pub colonne: usize,
    /// Largeur à l'appui.
    pub depart: f32,
    /// Abscisse du pointeur au premier déplacement (l'appui ne la donne
    /// pas) ; le pas perdu est d'un pixel.
    pub origine: Option<f32>,
}

impl Saisie {
    /// La poignée est le bord gauche : tirer vers la gauche élargit.
    pub fn largeur_a(&self, x: f32) -> f32 {
        self.depart + (self.origine.unwrap_or(x) - x)
    }
}

fn chemin() -> Option<PathBuf> {
    Some(hyprdesk_perfmon::regles::dossier()?.join("colonnes.json"))
}

impl Largeurs {
    /// Largeurs lues ; une colonne absente ou illisible garde la sienne.
    pub fn lire() -> Largeurs {
        chemin()
            .and_then(|p| std::fs::read_to_string(p).ok())
            .map(|s| Largeurs::depuis_json(&s))
            .unwrap_or_default()
    }

    fn depuis_json(s: &str) -> Largeurs {
        let mut l = Largeurs::default();
        if let Ok(m) = serde_json::from_str::<BTreeMap<String, f32>>(s) {
            for (i, cle) in CLES.iter().enumerate() {
                if let Some(&v) = m.get(*cle) {
                    l.poser(i, v);
                }
            }
        }
        l
    }

    fn en_json(&self) -> String {
        let m: BTreeMap<&str, f32> = CLES.iter().copied().zip(self.0).collect();
        serde_json::to_string_pretty(&m).unwrap_or_default() + "\n"
    }

    /// Écrit les largeurs (fichier remplacé d'un bloc).
    pub fn ecrire(&self) -> Result<(), String> {
        let p = chemin().ok_or("HOME inconnu")?;
        if let Some(d) = p.parent() {
            std::fs::create_dir_all(d).map_err(|e| format!("{} : {e}", d.display()))?;
        }
        let tmp = p.with_extension("json.tmp");
        std::fs::write(&tmp, self.en_json()).map_err(|e| format!("{} : {e}", tmp.display()))?;
        std::fs::rename(&tmp, &p).map_err(|e| format!("{} : {e}", p.display()))
    }

    pub fn poser(&mut self, i: usize, v: f32) {
        if let Some(l) = self.0.get_mut(i) {
            *l = if v.is_finite() {
                v.clamp(MIN, MAX)
            } else {
                DEFAUT[i]
            };
        }
    }

    pub fn remettre(&mut self, i: usize) {
        if i < DEFAUT.len() {
            self.0[i] = DEFAUT[i];
        }
    }

    /// Largeurs à dessiner dans `dispo` pixels : le nom d'abord, puis les
    /// colonnes. Trop étroit, les colonnes rétrécissent ensemble pour que
    /// le nom garde [`NOM_MIN`].
    pub fn disposer(&self, dispo: f32) -> (f32, [f32; 8]) {
        let ecarts = ECART * self.0.len() as f32;
        let somme: f32 = self.0.iter().sum();
        let place = (dispo - ecarts - NOM_MIN).max(0.0);
        let facteur = if somme > place { place / somme } else { 1.0 };
        let cols = self.0.map(|l| (l * facteur).floor());
        let nom = (dispo - ecarts - cols.iter().sum::<f32>()).max(0.0);
        (nom, cols)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn le_nom_prend_ce_qui_reste() {
        let l = Largeurs::default();
        let (nom, cols) = l.disposer(2000.0);
        assert_eq!(cols, DEFAUT);
        let total = nom + cols.iter().sum::<f32>() + ECART * 8.0;
        assert!((total - 2000.0).abs() < 0.01);
    }

    #[test]
    fn etroit_les_colonnes_retrecissent() {
        let (nom, cols) = Largeurs::default().disposer(600.0);
        assert!(nom >= NOM_MIN);
        assert!(cols.iter().zip(DEFAUT).all(|(c, d)| *c < d));
        assert!(nom + cols.iter().sum::<f32>() + ECART * 8.0 <= 600.0 + 0.01);
    }

    #[test]
    fn la_poignee_suit_le_pointeur() {
        let s = Saisie {
            colonne: 0,
            depart: 64.0,
            origine: Some(500.0),
        };
        assert_eq!(s.largeur_a(460.0), 104.0);
        assert_eq!(s.largeur_a(520.0), 44.0);
    }

    #[test]
    fn bornes_et_aller_retour() {
        let mut l = Largeurs::default();
        l.poser(1, 5.0);
        l.poser(7, f32::NAN);
        assert_eq!(l.0[1], MIN);
        assert_eq!(l.0[7], DEFAUT[7]);
        l.poser(2, 123.0);
        assert_eq!(Largeurs::depuis_json(&l.en_json()), l);
        // Une clé inconnue ou absente ne gêne pas.
        let p = Largeurs::depuis_json(r#"{"cpu": 99, "autre": 3}"#);
        assert_eq!(p.0[2], 99.0);
        assert_eq!(p.0[0], DEFAUT[0]);
    }
}
