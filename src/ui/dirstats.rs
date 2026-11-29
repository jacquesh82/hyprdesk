//! Occupation d'un dossier en graphique (MLG-417) : la vue que le Coup d'œil
//! pose pour un dossier, et que le panneau d'aperçu du dialogue de fichiers
//! reprend en compact.
//!
//! Le calcul vient du service du cœur (`crate::dirstats`) : le cache daté
//! d'abord, montré tout de suite ; s'il manque ou s'il est périmé, un
//! parcours hors du fil de l'interface, numéroté (`ql::Rendus` :
//! l'indicateur paraît s'il dure, un résultat périmé est ignoré) et
//! abandonné quand la surface passe à un autre fichier ou se ferme.
//! « Rafraîchir » recalcule toujours.
//!
//! Une barre empilée par catégorie de fichiers (couleurs tirées de l'accent
//! du thème, chacune avec sa ligne de légende : la couleur ne porte jamais
//! seule le sens), puis les plus gros sous-dossiers en jauges ; sous eux,
//! ce qui manque au compte, l'âge du calcul et « Rafraîchir ».

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Instant;

use iced::widget::{Space, button, column, container, progress_bar, row, scrollable, text};
use iced::{Alignment, Border, Color, Element, Length, Task};

use super::quicklook::Content;
use super::{App, Msg, color};
use crate::config::Rgba;
use crate::dirstats::{self as ds, CATEGORIES, Category, Stale, Stats};
use crate::quicklook as ql;

/// Un calcul lu du cache, et pourquoi il est à refaire s'il l'est.
#[derive(Debug, Clone)]
pub struct Gardé {
    pub stats: Arc<Stats>,
    pub périmé: Option<Stale>,
}

/// Dossier du cache des surfaces (celui du cœur ; à part sous les tests,
/// pour ne jamais écrire dans le vrai).
pub fn dossier_cache() -> PathBuf {
    if cfg!(test) {
        std::env::temp_dir().join(format!("hyprdesk-ui-dirstats-{}", std::process::id()))
    } else {
        ds::cache_dir()
    }
}

/// Le calcul gardé pour `root` (hors du fil de l'interface : une lecture de
/// fichier et un `stat`).
pub fn lire_gardé(root: &Path) -> Option<Gardé> {
    let st = ds::read_cache(&dossier_cache(), root)?;
    let mtime = std::fs::metadata(root)
        .ok()
        .map(|m| std::os::unix::fs::MetadataExt::mtime(&m));
    let périmé = ds::staleness(&st, ds::now(), mtime);
    Some(Gardé {
        stats: Arc::new(st),
        périmé,
    })
}

/// L'occupation montrée pour un dossier : le dernier chiffre connu, et le
/// calcul en cours.
#[derive(Debug, Clone)]
pub struct Occupation {
    pub root: PathBuf,
    /// Le chiffre montré : celui du cache, puis celui du dernier calcul.
    pub stats: Option<Arc<Stats>>,
    /// Le chiffre montré est périmé : un calcul le remplace.
    pub périmé: Option<Stale>,
    /// Le calcul demandé (indicateur, résultats périmés ignorés).
    pub calcul: ql::Rendus,
    /// Le dernier calcul n'a rien rendu : dossier illisible.
    pub échec: bool,
}

impl Occupation {
    pub fn de(root: PathBuf, gardé: Option<Gardé>) -> Self {
        let (stats, périmé) = match gardé {
            Some(g) => (Some(g.stats), g.périmé),
            None => (None, None),
        };
        Occupation {
            root,
            stats,
            périmé,
            calcul: ql::Rendus::default(),
            échec: false,
        }
    }

    /// Un calcul est à lancer à l'ouverture : rien de gardé, ou périmé.
    pub fn à_calculer(&self) -> bool {
        self.stats.is_none() || self.périmé.is_some()
    }

    /// Un calcul commence, sauf s'il en court déjà un : son numéro.
    pub fn commence(&mut self, now: Instant) -> Option<u64> {
        if self.calcul.en_cours.is_some() {
            return None;
        }
        self.échec = false;
        Some(self.calcul.commence(ql::Étape::Chargement, now))
    }

    /// Le résultat du calcul `n` arrive : vrai s'il était attendu.
    pub fn reçoit(&mut self, n: u64, st: Option<Arc<Stats>>) -> bool {
        if !self.calcul.termine(n) {
            return false;
        }
        match st {
            Some(st) => {
                self.stats = Some(st);
                self.périmé = None;
            }
            None => self.échec = true,
        }
        true
    }
}

/// Le calcul de `root`, hors du fil de l'interface, gardé ensuite dans le
/// cache ; abandonné dès que `garder` répond non (rien n'est alors gardé).
pub fn calcul(
    root: PathBuf,
    n: u64,
    garder: impl Fn() -> bool + Send + 'static,
    msg: fn(u64, Option<Arc<Stats>>) -> Msg,
) -> Task<Msg> {
    Task::perform(
        async move {
            tokio::task::spawn_blocking(move || {
                let r = ds::get(
                    &dossier_cache(),
                    &root,
                    true,
                    &ds::Limits::default(),
                    &garder,
                );
                // Abandonné : la surface est passée à autre chose, le
                // résultat serait ignoré.
                garder().then(|| r.map(|(st, _)| Arc::new(st)))
            })
            .await
            .ok()
            .flatten()
        },
        move |r| match r {
            Some(st) => msg(n, st),
            None => Msg::Noop,
        },
    )
}

/// Couleurs des catégories, dans l'ordre de [`CATEGORIES`] : la teinte de
/// l'accent puis cinq teintes réparties autour, à sa luminosité (bornée) et
/// à une chroma suffisante même pour un accent gris ; « Autres » neutre.
/// Toutes lisibles sur le fond (3:1, objets graphiques).
pub fn teintes(accent: Rgba, bg: Rgba, fg: Rgba) -> [Rgba; 7] {
    use crate::theme_engine::color as c;
    let o = c::to_oklch(accent);
    let l = o.l.clamp(0.45, 0.80);
    let chroma = o.c.max(0.12);
    let mut out = [accent; 7];
    for (i, slot) in out.iter_mut().enumerate().take(6) {
        let h = (o.h + 60.0 * i as f64).rem_euclid(360.0);
        *slot = c::ensure_contrast(c::from_oklch(c::Oklch { l, c: chroma, h }), bg, 3.0);
    }
    let (f, b) = (c::to_oklch(fg), c::to_oklch(bg));
    out[6] = c::ensure_contrast(
        c::from_oklch(c::Oklch {
            l: (f.l + b.l) / 2.0,
            c: 0.0,
            h: 0.0,
        }),
        bg,
        3.0,
    );
    out
}

/// Parts de la barre empilée, sur 1000 : une par catégorie non vide, au
/// moins 1 pour qu'elle se voie. Vide si rien ne pèse.
pub fn portions(st: &Stats) -> Vec<(Category, u16)> {
    if st.size == 0 {
        return Vec::new();
    }
    CATEGORIES
        .iter()
        .filter_map(|&c| {
            let t = st.share(c);
            (t.size > 0).then(|| {
                let p = (t.size as f64 * 1000.0 / st.size as f64).round() as u16;
                (c, p.max(1))
            })
        })
        .collect()
}

/// Une ligne de la liste des plus gros : son nom, ce qu'elle pèse.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ligne {
    pub name: String,
    pub size: u64,
}

/// Les `n` plus gros sous-dossiers directs, les fichiers posés à la racine
/// rangés parmi eux en une ligne, les dossiers au-delà du plafond en une
/// autre ; rien de vide.
pub fn plus_gros(st: &Stats, n: usize) -> Vec<Ligne> {
    let mut v: Vec<Ligne> = st
        .children
        .iter()
        .map(|c| Ligne {
            name: c.name.clone(),
            size: c.tally.size,
        })
        .collect();
    if st.loose.size > 0 {
        v.push(Ligne {
            name: crate::tr!("Fichiers de ce dossier").to_string(),
            size: st.loose.size,
        });
    }
    if let Some((k, t)) = st.other_children
        && t.size > 0
    {
        v.push(Ligne {
            name: crate::tr!("{n} autres dossiers", n = k),
            size: t.size,
        });
    }
    v.retain(|l| l.size > 0);
    v.sort_by_key(|l| std::cmp::Reverse(l.size));
    v.truncate(n);
    v
}

impl App {
    /// L'occupation d'un dossier : graphique, légende, plus gros
    /// sous-dossiers, notes, âge et « Rafraîchir » (`refresh`). `compact` :
    /// le panneau du dialogue de fichiers (une colonne, moins de lignes,
    /// sans la tête que le panneau montre déjà).
    #[allow(clippy::too_many_arguments)]
    pub(super) fn dirstats_view<'a>(
        &'a self,
        c: &'a Content,
        occ: Option<&'a Occupation>,
        quick: Option<String>,
        compact: bool,
        refresh: Msg,
        now: Instant,
        a: f32,
    ) -> Element<'a, Msg> {
        let ts = crate::ui::tokens::ts;
        let th = &self.cfg.general.theme;
        let fg = color(th.fg, a);
        let dim = Color { a: 0.6 * a, ..fg };
        let accent = color(th.accent, a);
        let stats = occ.and_then(|o| o.stats.as_deref());
        let calcul = occ.and_then(|o| o.calcul.indicateur(now));
        let mut col = column![].spacing(if compact { 10 } else { 14 });
        if !compact {
            let total = stats.map(ds::total_line).or(quick).unwrap_or_default();
            col = col.push(
                row![
                    self.file_icon(c, 48.0, fg, a),
                    column![
                        text(c.name.clone())
                            .font(self.title_font())
                            .size(ts(17.0))
                            .color(fg)
                            .wrapping(iced::widget::text::Wrapping::WordOrGlyph),
                        text(total).font(self.font).size(ts(13.0)).color(dim),
                    ]
                    .spacing(2),
                ]
                .spacing(14)
                .align_y(Alignment::Center),
            );
        } else if let Some(st) = stats {
            col = col.push(
                text(ds::total_line(st))
                    .font(self.font)
                    .size(ts(12.0))
                    .color(fg),
            );
        }
        match stats {
            Some(st) => {
                col = col.push(self.dirstats_barre(st, compact, a));
                col = col.push(self.dirstats_légende(st, compact, a));
                let lignes = plus_gros(st, if compact { 3 } else { 6 });
                if !lignes.is_empty() {
                    col = col.push(
                        crate::i18n::text("Plus gros sous-dossiers")
                            .font(self.font)
                            .size(ts(12.0))
                            .color(dim),
                    );
                    col = col.push(self.dirstats_plus_gros(st, &lignes, compact, a));
                }
                for n in ds::notes(st) {
                    col = col.push(text(n).font(self.font).size(ts(12.0)).color(accent));
                }
            }
            None if occ.is_some_and(|o| o.échec) => {
                col = col.push(
                    crate::i18n::text("Occupation indisponible : dossier illisible.")
                        .font(self.font)
                        .size(ts(12.0))
                        .color(accent),
                );
            }
            None => {
                // Rien de gardé : la piste vide de la barre, en attendant.
                col = col.push(self.dirstats_piste(compact, a));
            }
        }
        // Pied : l'âge (ou le calcul en cours) et « Rafraîchir ».
        let mut foot = row![].spacing(10).align_y(Alignment::Center);
        if let Some(r) = calcul {
            foot = foot.push(points(r, now, accent));
            let what = if stats.is_some() {
                crate::i18n::text("Mise à jour de l'occupation…")
            } else {
                crate::i18n::text("Calcul de l'occupation…")
            };
            foot = foot.push(what.font(self.font).size(ts(12.0)).color(dim));
        } else if let Some(st) = stats {
            foot = foot.push(
                text(ds::age(ds::now(), st.computed))
                    .font(self.font)
                    .size(ts(12.0))
                    .color(dim),
            );
        }
        foot = foot.push(Space::new().width(Length::Fill));
        let running = occ.is_some_and(|o| o.calcul.en_cours.is_some());
        let b = button(
            crate::i18n::text("Rafraîchir")
                .font(self.font)
                .size(ts(if compact { 12.0 } else { 13.0 })),
        )
        .padding(if compact { [4, 10] } else { [6, 14] })
        .style(button::secondary);
        foot = foot.push(if running { b } else { b.on_press(refresh) });
        col = col.push(foot);
        if compact {
            col.into()
        } else {
            scrollable(container(col).padding(iced::Padding {
                right: 12.0,
                ..iced::Padding::new(4.0)
            }))
            .width(Length::Fill)
            .height(Length::Fill)
            .into()
        }
    }

    /// La barre empilée : un segment par catégorie, à sa part.
    fn dirstats_barre<'a>(&'a self, st: &Stats, compact: bool, a: f32) -> Element<'a, Msg> {
        let parts = portions(st);
        if parts.is_empty() {
            return self.dirstats_piste(compact, a);
        }
        let th = &self.cfg.general.theme;
        let tons = teintes(th.accent, th.bg, th.fg);
        let h = if compact { 8.0 } else { 12.0 };
        let last = parts.len() - 1;
        row(parts.into_iter().enumerate().map(|(i, (cat, p))| {
            let teinte = color(tons[index(cat)], a);
            let mut radius = iced::border::Radius::default();
            if i == 0 {
                radius = radius.left(3.0);
            }
            if i == last {
                radius = radius.right(3.0);
            }
            container(Space::new())
                .width(Length::FillPortion(p))
                .height(h)
                .style(move |_| container::Style {
                    background: Some(teinte.into()),
                    border: Border {
                        radius,
                        ..Border::default()
                    },
                    ..Default::default()
                })
                .into()
        }))
        .spacing(2)
        .width(Length::Fill)
        .into()
    }

    /// La piste vide de la barre (rien de calculé, dossier vide).
    fn dirstats_piste<'a>(&'a self, compact: bool, a: f32) -> Element<'a, Msg> {
        let track = color(self.cfg.general.theme.fg, 0.15 * a);
        container(Space::new())
            .width(Length::Fill)
            .height(if compact { 8 } else { 12 })
            .style(move |_| container::Style {
                background: Some(track.into()),
                border: Border::default().rounded(3),
                ..Default::default()
            })
            .into()
    }

    /// Légende : une ligne par catégorie non vide, sa pastille, son nom, sa
    /// taille, son nombre de fichiers et sa part ; en deux colonnes hors du
    /// panneau compact.
    fn dirstats_légende<'a>(&'a self, st: &Stats, compact: bool, a: f32) -> Element<'a, Msg> {
        let ts = crate::ui::tokens::ts;
        let th = &self.cfg.general.theme;
        let tons = teintes(th.accent, th.bg, th.fg);
        let fg = color(th.fg, a);
        let dim = Color { a: 0.6 * a, ..fg };
        let size = ts(if compact { 12.0 } else { 13.0 });
        let lignes: Vec<Element<'a, Msg>> = CATEGORIES
            .iter()
            .filter(|&&c| st.share(c).files > 0)
            .map(|&cat| {
                let t = st.share(cat);
                let teinte = color(tons[index(cat)], a);
                let pastille =
                    container(Space::new().width(10).height(10)).style(move |_| container::Style {
                        background: Some(teinte.into()),
                        border: Border::default().rounded(3),
                        ..Default::default()
                    });
                let détail = if compact {
                    ds::percent(t.size, st.size)
                } else {
                    format!(
                        "{} · {}",
                        ds::files_label(t.files),
                        ds::percent(t.size, st.size)
                    )
                };
                row![
                    pastille,
                    crate::i18n::text(cat.label())
                        .font(self.font)
                        .size(size)
                        .color(fg)
                        .width(Length::Fill),
                    text(ds::short_size(t.size))
                        .font(self.font)
                        .size(size)
                        .color(fg),
                    text(détail).font(self.font).size(ts(12.0)).color(dim),
                ]
                .spacing(8)
                .align_y(Alignment::Center)
                .into()
            })
            .collect();
        if compact || lignes.len() < 2 {
            return column(lignes).spacing(4).into();
        }
        let half = lignes.len().div_ceil(2);
        let mut gauche = column![].spacing(6).width(Length::Fill);
        let mut droite = column![].spacing(6).width(Length::Fill);
        for (i, l) in lignes.into_iter().enumerate() {
            if i < half {
                gauche = gauche.push(l);
            } else {
                droite = droite.push(l);
            }
        }
        row![gauche, droite].spacing(28).into()
    }

    /// Les plus gros sous-dossiers : nom, jauge de sa part (piste `fg` à
    /// 15 %, accent, comme les jauges du Panorama), taille et part.
    fn dirstats_plus_gros<'a>(
        &'a self,
        st: &Stats,
        lignes: &[Ligne],
        compact: bool,
        a: f32,
    ) -> Element<'a, Msg> {
        let ts = crate::ui::tokens::ts;
        let th = &self.cfg.general.theme;
        let fg = color(th.fg, a);
        let dim = Color { a: 0.6 * a, ..fg };
        let accent = color(th.accent, a);
        let track = color(th.fg, 0.15 * a);
        let size = ts(if compact { 12.0 } else { 13.0 });
        let total = st.size.max(1) as f32;
        column(lignes.iter().map(|l| {
            let jauge = progress_bar(0.0..=total, l.size as f32)
                .girth(if compact { 4 } else { 6 })
                .length(Length::FillPortion(if compact { 2 } else { 3 }))
                .style(move |_| progress_bar::Style {
                    background: track.into(),
                    bar: accent.into(),
                    border: Border::default().rounded(3),
                });
            let mut r = row![
                container(
                    text(l.name.clone())
                        .font(self.font)
                        .size(size)
                        .color(fg)
                        .wrapping(iced::widget::text::Wrapping::None)
                )
                .clip(true)
                .width(Length::FillPortion(2)),
                jauge,
                text(ds::short_size(l.size))
                    .font(self.font)
                    .size(size)
                    .color(fg)
                    .width(if compact { 64 } else { 76 })
                    .align_x(iced::alignment::Horizontal::Right),
            ]
            .spacing(10)
            .align_y(Alignment::Center);
            if !compact {
                r = r.push(
                    text(ds::percent(l.size, st.size))
                        .font(self.font)
                        .size(ts(12.0))
                        .color(dim)
                        .width(44)
                        .align_x(iced::alignment::Horizontal::Right),
                );
            }
            r.into()
        }))
        .spacing(if compact { 4 } else { 6 })
        .into()
    }
}

/// Rang d'une catégorie dans [`CATEGORIES`] (et dans [`teintes`]).
fn index(c: Category) -> usize {
    CATEGORIES.iter().position(|x| *x == c).unwrap_or(6)
}

/// Les trois points de l'indicateur, en petit (immobiles en mouvement
/// réduit).
fn points<'a>(r: ql::Rendu, now: Instant, accent: Color) -> Element<'a, Msg> {
    let t = now.saturating_duration_since(r.début).as_secs_f32();
    let still = crate::ui::tokens::motion().reduced;
    row((0..3).map(|i| {
        let k = if still {
            0.7
        } else {
            0.3 + 0.7 * (0.5 + 0.5 * (t * 7.0 - i as f32 * 0.9).sin())
        };
        let c = Color {
            a: accent.a * k,
            ..accent
        };
        container(Space::new().width(6).height(6))
            .style(move |_| container::Style {
                background: Some(c.into()),
                border: Border::default().rounded(3),
                ..Default::default()
            })
            .into()
    }))
    .spacing(4)
    .into()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    fn stats() -> Stats {
        static N: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let d = std::env::temp_dir().join(format!(
            "hyprdesk-uids-{}-{}",
            std::process::id(),
            N.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
        ));
        let _ = std::fs::remove_dir_all(&d);
        for (p, n) in [
            ("photos/a.png", 6000),
            ("photos/b.jpg", 2000),
            ("code/main.rs", 1000),
            ("vide/.keep", 0),
            ("lisez-moi.md", 500),
        ] {
            let p = d.join(p);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, vec![0u8; n]).unwrap();
        }
        let st = ds::scan(&d, &ds::Limits::default(), &|| true).unwrap();
        std::fs::remove_dir_all(&d).unwrap();
        st
    }

    /// Parts de la barre : une par catégorie qui pèse, à sa part, au moins 1.
    #[test]
    fn portions_de_la_barre() {
        let st = stats();
        let p = portions(&st);
        assert_eq!(
            p,
            vec![
                (Category::Images, 842),
                (Category::Documents, 53),
                (Category::Code, 105),
            ]
        );
        let mut minuscule = st.clone();
        minuscule.size = 100_000_000;
        assert!(portions(&minuscule).iter().all(|&(_, x)| x >= 1));
        let mut vide = st;
        vide.size = 0;
        assert!(portions(&vide).is_empty());
    }

    /// Plus gros : du plus gros au plus petit, fichiers de la racine en une
    /// ligne, les vides écartés, bornés.
    #[test]
    fn plus_gros_sous_dossiers() {
        let st = stats();
        let l = plus_gros(&st, 6);
        let noms: Vec<&str> = l.iter().map(|l| l.name.as_str()).collect();
        assert_eq!(noms, ["photos", "code", "Fichiers de ce dossier"]);
        assert_eq!(l[0].size, 8000);
        assert_eq!(plus_gros(&st, 1).len(), 1);
    }

    /// Couleurs : distinctes, lisibles sur le fond (3:1), sur un thème
    /// sombre comme clair, même avec un accent gris.
    #[test]
    fn teintes_du_theme() {
        use crate::theme_engine::color::contrast;
        for (accent, bg, fg) in [
            (
                Rgba(0x7a, 0xa2, 0xf7, 255),
                Rgba(0x1a, 0x1b, 0x26, 255),
                Rgba(0xc0, 0xca, 0xf5, 255),
            ),
            (
                Rgba(0x2e, 0x6b, 0xd8, 255),
                Rgba(0xfa, 0xfa, 0xfa, 255),
                Rgba(0x20, 0x20, 0x20, 255),
            ),
            (
                Rgba(0x88, 0x88, 0x88, 255),
                Rgba(0x10, 0x10, 0x10, 255),
                Rgba(0xee, 0xee, 0xee, 255),
            ),
        ] {
            let t = teintes(accent, bg, fg);
            for (i, c) in t.iter().enumerate() {
                assert!(contrast(*c, bg) >= 2.95, "{i} : {c:?} sur {bg:?}");
                for d in &t[i + 1..] {
                    assert_ne!(c, d);
                }
            }
        }
    }

    /// Cache d'abord : rien de gardé ou périmé → calcul ; un calcul à la
    /// fois ; un résultat d'un autre numéro ignoré ; un échec dit.
    #[test]
    fn occupation_cache_puis_calcul() {
        let st = Arc::new(stats());
        let neuf = Occupation::de(
            PathBuf::from("/d"),
            Some(Gardé {
                stats: st.clone(),
                périmé: None,
            }),
        );
        assert!(!neuf.à_calculer());
        let mut vieux = Occupation::de(
            PathBuf::from("/d"),
            Some(Gardé {
                stats: st.clone(),
                périmé: Some(Stale::Old),
            }),
        );
        assert!(vieux.à_calculer());
        let t0 = Instant::now();
        let n = vieux.commence(t0).unwrap();
        assert_eq!(vieux.commence(t0), None, "un calcul à la fois");
        // L'ancien chiffre reste montré pendant le calcul, l'indicateur après
        // le seuil.
        assert!(vieux.stats.is_some());
        assert!(vieux.calcul.indicateur(t0).is_none());
        assert!(
            vieux
                .calcul
                .indicateur(t0 + Duration::from_millis(200))
                .is_some()
        );
        assert!(!vieux.reçoit(n + 7, None));
        assert!(vieux.reçoit(n, Some(st.clone())));
        assert_eq!(vieux.périmé, None);
        assert!(!vieux.à_calculer());
        let mut rien = Occupation::de(PathBuf::from("/d"), None);
        assert!(rien.à_calculer());
        let n = rien.commence(t0).unwrap();
        assert!(rien.reçoit(n, None));
        assert!(rien.échec && rien.stats.is_none());
        // Rafraîchir après un échec repart.
        assert!(rien.commence(t0).is_some());
        assert!(!rien.échec);
    }

    /// Le cache des surfaces : écrit par le calcul, relu, daté.
    #[test]
    fn cache_relu() {
        let d = std::env::temp_dir().join(format!("hyprdesk-uids-cache-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(d.join("a.txt"), "abc").unwrap();
        assert!(lire_gardé(&d).is_none());
        let (st, _) =
            ds::get(&dossier_cache(), &d, true, &ds::Limits::default(), &|| true).unwrap();
        let g = lire_gardé(&d).unwrap();
        assert_eq!(*g.stats, st);
        assert_eq!(g.périmé, None);
        std::fs::write(d.join("b.txt"), "de").unwrap();
        // Un élément ajouté : la date de la racine change (à la seconde près,
        // d'où la date forcée).
        let t = std::time::SystemTime::now() + Duration::from_secs(5);
        std::fs::File::open(&d).unwrap().set_modified(t).unwrap();
        assert_eq!(lire_gardé(&d).unwrap().périmé, Some(Stale::Changed));
        std::fs::remove_dir_all(&d).unwrap();
    }
}
