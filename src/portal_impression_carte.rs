//! Boîte d'impression du portail Print (FDO.28, MLG-425, étapes 3 et 4) :
//! une vraie fenêtre de dialogue ([`crate::portal_fenetre`]), au thème de
//! hyprdesk, rattachée à l'application qui imprime.
//!
//! Elle propose l'imprimante (et dit son état), les pages, les copies, le
//! recto verso, l'orientation, le format, la couleur et les pages par
//! feuille — chacun seulement si la file le sait faire ([`Contrôles`]). À
//! gauche, l'aperçu : la feuille dessinée (format, orientation, pages par
//! feuille) quand le document n'existe pas encore (`PreparePrint`), la
//! première page du fichier reçu (`Print` sans jeton, par `pdftoppm`, avec
//! l'indicateur de rendu du Coup d'œil, [`crate::quicklook::Rendus`]) ;
//! `pdftoppm` absent ou fichier illisible : la feuille dessinée, et pourquoi.
//! Le nombre de pages du fichier (`pdfinfo`) borne alors la plage saisie.
//!
//! Sans CUPS (absent, arrêté, sans imprimante), la boîte le dit et ne permet
//! qu'« Annuler ». « Annuler », Échap ou la fenêtre fermée → réponse 1 ;
//! Entrée imprime quand c'est permis (HIG PRES-01, comme la carte polkit).
//!
//! La logique de la boîte ([`Boîte::update`], [`Boîte::choix_final`]) ne
//! dépend d'aucune fenêtre : elle est testée, et la même vue sert la scène
//! `impression` de `hyprdesk preview`.

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use iced::widget::image::Handle;
use iced::widget::{
    Space, button, column, container, pick_list, row, scrollable, text, text_input,
};
use iced::{Alignment, Border, Color, Element, Length, Task};
use iced_layershell::build_pattern::daemon;
use iced_layershell::settings::{LayerShellSettings, Settings, StartMode};
use iced_layershell::to_layer_message;

use crate::config::Rgba;
use crate::cups::{Cups, Format, Imprimante, État, ÉtatFile};
use crate::portal_carte::{Look, MARGE, NAMESPACE, look, préparer};
use crate::portal_fenetre;
use crate::portal_impression::{self as pi, Choix, Options, Orientation, Pages, RectoVerso};
use crate::portal_impression_bus::Entrée;
use crate::portal_socle::Fermeture;
use crate::quicklook as ql;

/// Taille de la fenêtre (logique).
pub const TAILLE: (u32, u32) = (800, 600);
/// Cadre de l'aperçu, en pixels logiques.
const CADRE: (f32, f32) = (220.0, 290.0);
/// Cadence à laquelle la boîte regarde si la demande a été abandonnée (et
/// anime l'indicateur de rendu).
const VEILLE: Duration = Duration::from_millis(150);
/// Temps laissé à `pdfinfo` et à `pdftoppm` pour la première page.
const RENDU_LIMITE: Duration = Duration::from_secs(15);
/// Côté de la première page rendue (pixels).
const RENDU_CÔTÉ: u32 = 600;

/// Titre de la fenêtre (sa classe est `portal_fenetre::CLASSE`).
pub fn titre_fenêtre() -> String {
    crate::i18n::tr("Impression").to_string()
}

/// Ce que la boîte propose, selon la file et la demande.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Contrôles {
    /// « Page actuelle » (`has_current_page`).
    pub page_actuelle: bool,
    /// « Sélection » (`has_selected_pages`).
    pub sélection: bool,
    /// La file imprime recto verso.
    pub recto_verso: bool,
    /// La file imprime en couleur et en niveaux de gris.
    pub couleur: bool,
    /// Pages par feuille proposées (une seule valeur : rien à choisir).
    pub par_feuille: Vec<u32>,
    pub copies_max: u32,
}

/// Les contrôles de la boîte pour la file `p` et les options de la demande.
pub fn contrôles(p: &Imprimante, o: &Options) -> Contrôles {
    Contrôles {
        page_actuelle: o.page_actuelle,
        sélection: o.sélection,
        recto_verso: p.recto_verso(),
        couleur: p.couleur_au_choix,
        par_feuille: if p.par_feuille.len() > 1 {
            p.par_feuille.clone()
        } else {
            Vec::new()
        },
        copies_max: p.copies_max.max(1),
    }
}

/// Le choix des pages dans la boîte.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Toutes,
    Actuelle,
    Sélection,
    Plages,
}

impl Mode {
    fn de(p: &Pages) -> Mode {
        match p {
            Pages::Toutes => Mode::Toutes,
            Pages::Actuelle => Mode::Actuelle,
            Pages::Sélection => Mode::Sélection,
            Pages::Plages(_) => Mode::Plages,
        }
    }
}

/// Une plage saisie qui ne s'imprime pas.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlageFautive {
    Vide,
    /// Zéro, borne inversée, texte.
    Illisible,
    /// La plage commence après la dernière page du document.
    AuDelà {
        total: u32,
    },
}

impl PlageFautive {
    pub fn texte(self) -> String {
        match self {
            PlageFautive::Vide => {
                crate::i18n::tr("Indiquez les pages, par exemple 1-3, 5.").to_string()
            }
            PlageFautive::Illisible => {
                crate::i18n::tr("Pages illisibles : écrivez par exemple 1-3, 5.").to_string()
            }
            PlageFautive::AuDelà { total } => crate::tr!(
                "Le document s'arrête à la page {total}.",
                total = total.to_string()
            ),
        }
    }
}

/// La plage saisie (à partir de 1), bornée par le nombre de pages du
/// document quand on le sait : une plage qui commence au-delà est refusée,
/// une qui le dépasse est coupée à la dernière page.
pub fn plage_saisie(texte: &str, total: Option<u32>) -> Result<Vec<(u32, u32)>, PlageFautive> {
    if texte.trim().is_empty() {
        return Err(PlageFautive::Vide);
    }
    let v = pi::plages_lues(texte).ok_or(PlageFautive::Illisible)?;
    match total {
        Some(t) if v.iter().any(|&(a, _)| a > t) => Err(PlageFautive::AuDelà { total: t }),
        Some(t) => Ok(v.into_iter().map(|(a, b)| (a, b.min(t))).collect()),
        None => Ok(v),
    }
}

/// Les pages posées sur une feuille, en colonnes et lignes : sur une feuille
/// en hauteur, deux pages l'une sous l'autre (chacune tournée), quatre en
/// deux sur deux… ; transposé sur une feuille en largeur.
pub fn grille(n: u32, en_largeur: bool) -> (u32, u32) {
    let (c, l) = match n {
        0 | 1 => (1, 1),
        2 => (1, 2),
        4 => (2, 2),
        6 => (2, 3),
        9 => (3, 3),
        16 => (4, 4),
        n => {
            let c = (n as f64).sqrt().ceil() as u32;
            (c, n.div_ceil(c))
        }
    };
    if en_largeur { (l, c) } else { (c, l) }
}

/// La feuille dessinée, à l'échelle du format et dans son orientation, tenue
/// dans `cadre`.
pub fn feuille(format: &Format, orientation: Orientation, cadre: (f32, f32)) -> (f32, f32) {
    let (a, b) = (format.largeur_mm as f32, format.hauteur_mm as f32);
    let (mut l, mut h) = (a.min(b), a.max(b));
    if !(l > 0.0 && h > 0.0) {
        (l, h) = (210.0, 297.0);
    }
    if orientation.en_largeur() {
        (l, h) = (h, l);
    }
    let k = (cadre.0 / l).min(cadre.1 / h);
    (l * k, h * k)
}

/// La légende de l'aperçu : « A4, portrait · recto verso, bord long · 2 pages
/// par feuille ».
pub fn légende(c: &Choix) -> String {
    let format = c.format.nom_court().unwrap_or_else(|| c.format.libellé());
    let sens = if c.orientation.en_largeur() {
        crate::i18n::tr("paysage")
    } else {
        crate::i18n::tr("portrait")
    };
    let mut v = vec![format!("{format}, {sens}")];
    match c.recto_verso {
        RectoVerso::Recto => {}
        RectoVerso::BordLong => v.push(crate::i18n::tr("recto verso, bord long").to_string()),
        RectoVerso::BordCourt => v.push(crate::i18n::tr("recto verso, bord court").to_string()),
    }
    if c.par_feuille > 1 {
        v.push(crate::tr!(
            "{n} pages par feuille",
            n = c.par_feuille.to_string()
        ));
    }
    v.join(" · ")
}

/// Ce que montre l'aperçu.
#[derive(Debug, Clone)]
pub enum Aperçu {
    /// Le document n'existe pas encore (`PreparePrint`) : la feuille dessinée.
    Schéma,
    /// La première page du fichier reçu.
    Page(Handle),
    /// La première page n'a pas pu être rendue : la feuille dessinée, et
    /// pourquoi.
    Indisponible(String),
}

/// Une entrée de liste : sa valeur, son libellé.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Nommé {
    pub valeur: String,
    pub libellé: String,
}

impl std::fmt::Display for Nommé {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.libellé)
    }
}

/// Un geste dans la boîte.
#[derive(Debug, Clone)]
pub enum Action {
    Imprimante(Nommé),
    Mode(Mode),
    Plage(String),
    /// +1 ou −1 exemplaire.
    Copies(i32),
    Assembler(bool),
    RectoVerso(RectoVerso),
    Orientation(Orientation),
    Format(Nommé),
    Couleur(bool),
    ParFeuille(u32),
    Imprimer,
    Annuler,
}

/// Ce que la boîte a décidé.
#[derive(Debug, Clone, PartialEq)]
pub enum Décision {
    Imprimer(Choix),
    Annuler,
}

/// L'état de la boîte.
pub(crate) struct Boîte {
    pub look: Look,
    /// Le titre de la demande (le nom du document).
    pub titre: String,
    pub cups: Cups,
    pub options: Options,
    /// `None` sans file.
    pub choix: Option<Choix>,
    pub mode: Mode,
    /// La plage saisie, telle quelle.
    pub plage: String,
    /// Le nombre de pages du fichier reçu (`pdfinfo`), quand on le sait.
    pub total: Option<u32>,
    pub aperçu: Aperçu,
    /// Le rendu de la première page (indicateur, résultat périmé ignoré).
    pub rendus: ql::Rendus,
}

impl Boîte {
    pub fn new(
        look: Look,
        titre: String,
        cups: Cups,
        départ: Option<Choix>,
        options: Options,
    ) -> Self {
        let (mode, plage) = match départ.as_ref().map(|c| &c.pages) {
            Some(Pages::Plages(v)) => (Mode::Plages, pi::texte_des_plages(v)),
            Some(p) => (Mode::de(p), String::new()),
            None => (Mode::Toutes, String::new()),
        };
        Boîte {
            look,
            titre,
            cups,
            options,
            choix: départ,
            mode,
            plage,
            total: None,
            aperçu: Aperçu::Schéma,
            rendus: ql::Rendus::default(),
        }
    }

    /// La file choisie.
    pub fn imprimante(&self) -> Option<&Imprimante> {
        let c = self.choix.as_ref()?;
        self.cups.imprimantes.iter().find(|p| p.nom == c.imprimante)
    }

    /// La plage saisie, lue.
    pub fn plage_lue(&self) -> Result<Vec<(u32, u32)>, PlageFautive> {
        plage_saisie(&self.plage, self.total)
    }

    /// Le choix à imprimer, si l'impression est permise : CUPS prêt, une
    /// file qui accepte les travaux, une plage lisible.
    pub fn choix_final(&self) -> Option<Choix> {
        if self.cups.état != État::Prêt {
            return None;
        }
        let p = self.imprimante()?;
        if !p.accepte {
            return None;
        }
        let mut c = self.choix.clone()?;
        c.pages = match self.mode {
            Mode::Toutes => Pages::Toutes,
            Mode::Actuelle if self.options.page_actuelle => Pages::Actuelle,
            Mode::Sélection if self.options.sélection => Pages::Sélection,
            Mode::Actuelle | Mode::Sélection => Pages::Toutes,
            Mode::Plages => Pages::Plages(self.plage_lue().ok()?),
        };
        Some(c)
    }

    /// Un geste : la décision quand la boîte se ferme.
    pub fn update(&mut self, a: Action) -> Option<Décision> {
        match a {
            Action::Imprimer => return self.choix_final().map(Décision::Imprimer),
            Action::Annuler => return Some(Décision::Annuler),
            Action::Imprimante(n) => {
                // Une file inconnue : le choix d'avant reste.
                if let Some(p) = self.cups.imprimantes.iter().find(|p| p.nom == n.valeur)
                    && let Some(c) = self.choix.take()
                {
                    self.choix = Some(pi::adapter(c, p));
                }
            }
            Action::Mode(m) => {
                self.mode = m;
                if m == Mode::Plages
                    && self.plage.trim().is_empty()
                    && let Some(t) = self.total
                {
                    self.plage = if t > 1 {
                        format!("1-{t}")
                    } else {
                        "1".to_string()
                    };
                }
            }
            Action::Plage(s) => self.plage = s,
            a => {
                let p = self.imprimante().cloned()?;
                let c = self.choix.as_mut()?;
                match a {
                    Action::Copies(d) => {
                        let n = (c.copies as i64 + d as i64).clamp(1, p.copies_max.max(1) as i64);
                        c.copies = n as u32;
                    }
                    Action::Assembler(b) => c.assembler = b,
                    Action::RectoVerso(r) if p.recto_verso() || r == RectoVerso::Recto => {
                        c.recto_verso = r
                    }
                    Action::Orientation(o) => c.orientation = o,
                    Action::Format(n) => {
                        if let Some(f) = p.format(&n.valeur) {
                            c.format = f.clone();
                        }
                    }
                    Action::Couleur(b) if p.couleur_au_choix => c.couleur = b,
                    Action::ParFeuille(n) if p.par_feuille.contains(&n) => c.par_feuille = n,
                    _ => {}
                }
            }
        }
        None
    }

    /// Le rendu `numéro` de la première page arrive : pris s'il est attendu,
    /// ignoré s'il est périmé (rendu abandonné au délai).
    pub fn rendu_reçu(&mut self, numéro: u64, total: Option<u32>, page: Result<Vec<u8>, String>) {
        if !self.rendus.termine(numéro) {
            return;
        }
        self.total = total.filter(|t| *t > 0);
        self.aperçu = match page {
            Ok(b) => Aperçu::Page(Handle::from_bytes(b)),
            Err(e) => Aperçu::Indisponible(e),
        };
    }

    /// Le rendu en cours a passé son délai : abandonné, la feuille dessinée.
    pub fn veille(&mut self, now: Instant) {
        if self.rendus.abandonne_si_dépassé(now).is_some() {
            self.aperçu = Aperçu::Indisponible(
                crate::i18n::tr("L'aperçu de la page a pris trop de temps.").to_string(),
            );
        }
    }
}

/// La commande de `pdftoppm` qui rend la première page de `pdf` dans
/// `<préfixe>.png`.
pub fn commande_aperçu(pdf: &Path, préfixe: &Path) -> (String, Vec<OsString>) {
    let s = |x: &str| OsString::from(x);
    (
        "pdftoppm".to_string(),
        vec![
            s("-png"),
            s("-singlefile"),
            s("-f"),
            s("1"),
            s("-l"),
            s("1"),
            s("-scale-to"),
            s(&RENDU_CÔTÉ.to_string()),
            pdf.into(),
            préfixe.into(),
        ],
    )
}

/// Le nombre de pages du fichier reçu (`pdfinfo`) et sa première page en
/// PNG (`pdftoppm`), rendue à côté de lui puis effacée. Bloquant.
pub fn rendre(fichier: &Path) -> (Option<u32>, Result<Vec<u8>, String>) {
    let total = crate::launch::executable("pdfinfo")
        .then(|| ql::run_tool("pdfinfo", &[fichier.into()], RENDU_LIMITE))
        .flatten()
        .and_then(|o| ql::parse_pdfinfo_pages(&o));
    if !crate::launch::executable("pdftoppm") {
        return (
            total,
            Err(
                crate::i18n::tr("Aperçu de la page indisponible : installer poppler (pdftoppm).")
                    .to_string(),
            ),
        );
    }
    let nom = fichier
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| "document".into());
    let préfixe = fichier.with_file_name(format!("{nom}-apercu"));
    let png = PathBuf::from(format!("{}.png", préfixe.display()));
    let (prog, args) = commande_aperçu(fichier, &préfixe);
    let _ = ql::run_tool(&prog, &args, RENDU_LIMITE);
    let lu = std::fs::read(&png);
    let _ = std::fs::remove_file(&png);
    match lu {
        Ok(b) if !b.is_empty() => (total, Ok(b)),
        _ => (
            total,
            Err(crate::i18n::tr(
                "Aperçu de la page indisponible : le document reçu n'est pas un PDF lisible.",
            )
            .to_string()),
        ),
    }
}

fn couleur(rgba: Rgba, a: f32) -> Color {
    Color::from_rgba(
        rgba.0 as f32 / 255.0,
        rgba.1 as f32 / 255.0,
        rgba.2 as f32 / 255.0,
        a * rgba.3 as f32 / 255.0,
    )
}

impl Boîte {
    /// La vue de la boîte (la fenêtre, la scène d'aperçu).
    pub fn view(&self, now: Instant) -> Element<'_, Action> {
        let l = &self.look;
        let r = crate::theme::readable(l.fg, l.bg, l.accent);
        let c = couleur;
        let (font, gras) = (l.font, l.title_font);
        let étiquette = move |s: String| -> Element<'static, Action> {
            container(text(s).font(font).size(13).color(c(r.dim, 1.0)))
                .padding([6, 0])
                .width(130)
                .into()
        };
        let secondaire = move |label: String, msg: Option<Action>| {
            button(text(label).font(font).size(13).color(c(r.fg, 1.0)))
                .padding([6, 14])
                .style(move |_t, s| iced::widget::button::Style {
                    background: Some(
                        if matches!(s, iced::widget::button::Status::Hovered) {
                            c(r.fg, 0.08)
                        } else {
                            Color::TRANSPARENT
                        }
                        .into(),
                    ),
                    border: Border {
                        radius: 10.0.into(),
                        width: 1.0,
                        color: c(r.edge, 1.0),
                    },
                    ..iced::widget::button::Style::default()
                })
                .on_press_maybe(msg)
        };
        // Un choix parmi quelques-uns : des boutons accolés, l'actif à
        // l'accent.
        let segments = move |v: Vec<(String, bool, Action)>| -> Element<'static, Action> {
            let mut rang = row![].spacing(6);
            for (label, actif, msg) in v {
                rang = rang.push(
                    button(
                        text(label)
                            .font(font)
                            .size(13)
                            .color(c(if actif { r.on_button } else { r.fg }, 1.0)),
                    )
                    .padding([5, 12])
                    .style(move |_t, s| iced::widget::button::Style {
                        background: Some(
                            if actif {
                                c(r.button, 1.0)
                            } else if matches!(s, iced::widget::button::Status::Hovered) {
                                c(r.fg, 0.08)
                            } else {
                                Color::TRANSPARENT
                            }
                            .into(),
                        ),
                        border: Border {
                            radius: 8.0.into(),
                            width: if actif { 0.0 } else { 1.0 },
                            color: c(r.edge, 1.0),
                        },
                        ..iced::widget::button::Style::default()
                    })
                    .on_press(msg),
                );
            }
            rang.wrap().vertical_spacing(6).into()
        };
        let liste_style = move |_t: &iced::Theme, s: pick_list::Status| pick_list::Style {
            text_color: c(r.fg, 1.0),
            placeholder_color: c(r.dim, 1.0),
            handle_color: c(r.dim, 1.0),
            background: c(l.bg, 1.0).into(),
            border: Border {
                radius: 8.0.into(),
                width: 1.0,
                color: c(
                    if matches!(s, pick_list::Status::Opened { .. }) {
                        r.focus
                    } else {
                        r.edge
                    },
                    1.0,
                ),
            },
        };
        let menu_style = move |_t: &iced::Theme| iced::overlay::menu::Style {
            background: c(l.bg, 1.0).into(),
            border: Border {
                radius: 8.0.into(),
                width: 1.0,
                color: c(r.edge, 1.0),
            },
            text_color: c(r.fg, 1.0),
            selected_text_color: c(r.on_button, 1.0),
            selected_background: c(r.button, 1.0).into(),
            shadow: iced::Shadow::default(),
        };

        let titre = if self.titre.trim().is_empty() {
            crate::i18n::tr("Imprimer").to_string()
        } else {
            crate::tr!("Imprimer « {titre} »", titre = self.titre.as_str())
        };
        let en_tête = text(titre)
            .font(gras)
            .size(17)
            .color(c(r.fg, 1.0))
            .wrapping(iced::widget::text::Wrapping::WordOrGlyph);

        let corps: Element<'_, Action> = match (&self.cups.état, self.imprimante(), &self.choix) {
            (État::Prêt, Some(p), Some(choix)) => {
                let k = contrôles(p, &self.options);
                let mut col = column![].spacing(14);
                // Imprimante.
                let files: Vec<Nommé> = self
                    .cups
                    .imprimantes
                    .iter()
                    .map(|p| Nommé {
                        valeur: p.nom.clone(),
                        libellé: p.description.clone(),
                    })
                    .collect();
                let actuelle = files.iter().find(|n| n.valeur == p.nom).cloned();
                let mut état = p.état_en_clair();
                if !p.lieu.is_empty() {
                    état = format!("{état} · {}", p.lieu);
                }
                let gênée = !p.accepte || p.état == ÉtatFile::Arrêtée;
                col = col.push(
                    row![
                        étiquette(crate::i18n::tr("Imprimante").to_string()),
                        column![
                            pick_list(files, actuelle, Action::Imprimante)
                                .font(font)
                                .text_size(13)
                                .padding([6, 12])
                                .width(Length::Fill)
                                .style(liste_style)
                                .menu_style(menu_style),
                            text(état)
                                .font(font)
                                .size(12)
                                .color(c(if gênée { r.warning } else { r.dim }, 1.0)),
                        ]
                        .spacing(4)
                        .width(Length::Fill),
                    ]
                    .spacing(12)
                    .align_y(Alignment::Start),
                );
                // Pages.
                let mut modes = vec![(
                    crate::i18n::tr("Toutes").to_string(),
                    self.mode == Mode::Toutes,
                    Action::Mode(Mode::Toutes),
                )];
                if k.page_actuelle {
                    modes.push((
                        crate::i18n::tr("Page actuelle").to_string(),
                        self.mode == Mode::Actuelle,
                        Action::Mode(Mode::Actuelle),
                    ));
                }
                if k.sélection {
                    modes.push((
                        crate::i18n::tr("Sélection").to_string(),
                        self.mode == Mode::Sélection,
                        Action::Mode(Mode::Sélection),
                    ));
                }
                modes.push((
                    crate::i18n::tr("Plage").to_string(),
                    self.mode == Mode::Plages,
                    Action::Mode(Mode::Plages),
                ));
                let mut pages = column![segments(modes)].spacing(6).width(Length::Fill);
                if self.mode == Mode::Plages {
                    let fautive = self.plage_lue().err();
                    let bord = if fautive.is_some() { r.error } else { r.edge };
                    pages = pages.push(
                        text_input("1-3, 5", &self.plage)
                            .font(font)
                            .size(13)
                            .padding([6, 10])
                            .width(200)
                            .on_input(Action::Plage)
                            .style(move |_, s| iced::widget::text_input::Style {
                                background: c(l.bg, 1.0).into(),
                                border: Border::default().rounded(8).width(1).color(
                                    if matches!(s, iced::widget::text_input::Status::Focused { .. })
                                    {
                                        c(r.focus, 1.0)
                                    } else {
                                        c(bord, 1.0)
                                    },
                                ),
                                icon: c(r.fg, 1.0),
                                placeholder: c(r.dim, 1.0),
                                value: c(r.fg, 1.0),
                                selection: c(r.focus, 0.4),
                            }),
                    );
                    if let Some(e) = fautive {
                        pages =
                            pages.push(text(e.texte()).font(font).size(12).color(c(r.error, 1.0)));
                    }
                }
                if let Some(t) = self.total {
                    pages = pages.push(
                        text(crate::tr!(
                            "Pages du document : {total}",
                            total = t.to_string()
                        ))
                        .font(font)
                        .size(12)
                        .color(c(r.dim, 1.0)),
                    );
                }
                col = col.push(
                    row![étiquette(crate::i18n::tr("Pages").to_string()), pages]
                        .spacing(12)
                        .align_y(Alignment::Start),
                );
                // Copies.
                let mut copies = column![
                    row![
                        secondaire(
                            "−".to_string(),
                            (choix.copies > 1).then_some(Action::Copies(-1))
                        ),
                        text(choix.copies.to_string())
                            .font(gras)
                            .size(15)
                            .color(c(r.fg, 1.0))
                            .width(36)
                            .align_x(Alignment::Center),
                        secondaire(
                            "+".to_string(),
                            (choix.copies < k.copies_max).then_some(Action::Copies(1))
                        ),
                    ]
                    .spacing(6)
                    .align_y(Alignment::Center)
                ]
                .spacing(6)
                .width(Length::Fill);
                // Plusieurs exemplaires : assemblés ou page par page.
                if choix.copies > 1 {
                    copies = copies.push(segments(vec![
                        (
                            crate::i18n::tr("Assemblées").to_string(),
                            choix.assembler,
                            Action::Assembler(true),
                        ),
                        (
                            crate::i18n::tr("Page par page").to_string(),
                            !choix.assembler,
                            Action::Assembler(false),
                        ),
                    ]));
                }
                col = col.push(
                    row![étiquette(crate::i18n::tr("Copies").to_string()), copies]
                        .spacing(12)
                        .align_y(Alignment::Start),
                );
                // Recto verso.
                if k.recto_verso {
                    col = col.push(
                        row![
                            étiquette(crate::i18n::tr("Recto verso").to_string()),
                            segments(vec![
                                (
                                    crate::i18n::tr("Recto seul").to_string(),
                                    choix.recto_verso == RectoVerso::Recto,
                                    Action::RectoVerso(RectoVerso::Recto),
                                ),
                                (
                                    crate::i18n::tr("Bord long").to_string(),
                                    choix.recto_verso == RectoVerso::BordLong,
                                    Action::RectoVerso(RectoVerso::BordLong),
                                ),
                                (
                                    crate::i18n::tr("Bord court").to_string(),
                                    choix.recto_verso == RectoVerso::BordCourt,
                                    Action::RectoVerso(RectoVerso::BordCourt),
                                ),
                            ]),
                        ]
                        .spacing(12)
                        .align_y(Alignment::Center),
                    );
                }
                // Orientation.
                col = col.push(
                    row![
                        étiquette(crate::i18n::tr("Orientation").to_string()),
                        segments(vec![
                            (
                                crate::i18n::tr("Portrait").to_string(),
                                !choix.orientation.en_largeur(),
                                Action::Orientation(Orientation::Portrait),
                            ),
                            (
                                crate::i18n::tr("Paysage").to_string(),
                                choix.orientation.en_largeur(),
                                Action::Orientation(Orientation::Paysage),
                            ),
                        ]),
                    ]
                    .spacing(12)
                    .align_y(Alignment::Center),
                );
                // Format.
                let mut formats: Vec<Nommé> = p
                    .formats
                    .iter()
                    .map(|f| Nommé {
                        valeur: f.pwg.clone(),
                        libellé: f.libellé(),
                    })
                    .collect();
                if !formats.iter().any(|n| n.valeur == choix.format.pwg) {
                    formats.insert(
                        0,
                        Nommé {
                            valeur: choix.format.pwg.clone(),
                            libellé: choix.format.libellé(),
                        },
                    );
                }
                let format = formats
                    .iter()
                    .find(|n| n.valeur == choix.format.pwg)
                    .cloned();
                col = col.push(
                    row![
                        étiquette(crate::i18n::tr("Format").to_string()),
                        pick_list(formats, format, Action::Format)
                            .font(font)
                            .text_size(13)
                            .padding([6, 12])
                            .width(Length::Fill)
                            .style(liste_style)
                            .menu_style(menu_style),
                    ]
                    .spacing(12)
                    .align_y(Alignment::Center),
                );
                // Couleur.
                if k.couleur {
                    col = col.push(
                        row![
                            étiquette(crate::i18n::tr("Couleur").to_string()),
                            segments(vec![
                                (
                                    crate::i18n::tr("Couleur").to_string(),
                                    choix.couleur,
                                    Action::Couleur(true),
                                ),
                                (
                                    crate::i18n::tr("Niveaux de gris").to_string(),
                                    !choix.couleur,
                                    Action::Couleur(false),
                                ),
                            ]),
                        ]
                        .spacing(12)
                        .align_y(Alignment::Center),
                    );
                }
                // Pages par feuille.
                if !k.par_feuille.is_empty() {
                    col = col.push(
                        row![
                            étiquette(crate::i18n::tr("Pages par feuille").to_string()),
                            segments(
                                k.par_feuille
                                    .iter()
                                    .map(|n| {
                                        (
                                            n.to_string(),
                                            choix.par_feuille == *n,
                                            Action::ParFeuille(*n),
                                        )
                                    })
                                    .collect()
                            ),
                        ]
                        .spacing(12)
                        .align_y(Alignment::Center),
                    );
                }
                row![
                    self.vue_aperçu(choix, now),
                    scrollable(col.padding(iced::Padding {
                        right: 12.0,
                        ..iced::Padding::ZERO
                    }))
                    .width(Length::Fill)
                    .height(Length::Fill),
                ]
                .spacing(24)
                .height(Length::Fill)
                .into()
            }
            (état, _, _) => {
                let conseil = match état {
                    État::Absent(_) => {
                        crate::i18n::tr("Installez le paquet cups, puis ajoutez une imprimante.")
                    }
                    État::Arrêté => crate::i18n::tr(
                        "Démarrez-le (systemctl enable --now cups.socket), puis rouvrez cette boîte.",
                    ),
                    _ => crate::i18n::tr(
                        "Ajoutez une imprimante dans CUPS (http://localhost:631), puis rouvrez cette boîte.",
                    ),
                };
                container(
                    column![
                        text(état.texte())
                            .font(gras)
                            .size(15)
                            .color(c(r.warning, 1.0)),
                        text(conseil.to_string())
                            .font(font)
                            .size(13)
                            .color(c(r.dim, 1.0)),
                    ]
                    .spacing(8)
                    .max_width(480)
                    .align_x(Alignment::Center),
                )
                .center(Length::Fill)
                .into()
            }
        };

        let imprimable = self.choix_final().is_some();
        let raison = match self.imprimante() {
            Some(p) if !p.accepte => {
                Some(crate::i18n::tr("Cette imprimante refuse les travaux.").to_string())
            }
            _ => None,
        };
        let mut pied = row![
            secondaire(
                crate::i18n::tr("Annuler").to_string(),
                Some(Action::Annuler)
            ),
            Space::new().width(Length::Fill),
        ]
        .spacing(10)
        .align_y(Alignment::Center);
        if let Some(x) = raison {
            pied = pied.push(text(x).font(font).size(12).color(c(r.warning, 1.0)));
        }
        if self.cups.état == État::Prêt {
            pied = pied.push(
                button(
                    text(pi::libellé_d_acceptation(&self.options))
                        .font(font)
                        .size(13)
                        .color(c(r.on_button, if imprimable { 1.0 } else { 0.5 })),
                )
                .padding([8, 18])
                .style(move |_t, _s| iced::widget::button::Style {
                    background: Some(c(r.button, if imprimable { 1.0 } else { 0.4 }).into()),
                    border: Border {
                        radius: 10.0.into(),
                        width: 0.0,
                        color: Color::TRANSPARENT,
                    },
                    ..iced::widget::button::Style::default()
                })
                .on_press_maybe(imprimable.then_some(Action::Imprimer)),
            );
        }
        container(column![en_tête, corps, pied].spacing(16))
            .padding(MARGE)
            .width(Length::Fill)
            .height(Length::Fill)
            .style(move |_t| iced::widget::container::Style {
                background: Some(c(l.bg, 1.0).into()),
                ..iced::widget::container::Style::default()
            })
            .into()
    }

    /// L'aperçu : la première page rendue, l'indicateur pendant le rendu, la
    /// feuille dessinée sinon ; la légende du choix dessous.
    fn vue_aperçu(&self, choix: &Choix, now: Instant) -> Element<'_, Action> {
        let l = &self.look;
        let r = crate::theme::readable(l.fg, l.bg, l.accent);
        let c = couleur;
        let font = l.font;
        let haut: Element<'_, Action> = if let Some(rendu) = self.rendus.indicateur(now) {
            let t = now.saturating_duration_since(rendu.début).as_secs_f32();
            let fixe = crate::ui::tokens::motion().reduced;
            let mut points = row![].spacing(8);
            for i in 0..3 {
                let k = if fixe {
                    0.7
                } else {
                    0.3 + 0.7 * (0.5 + 0.5 * (t * 7.0 - i as f32 * 0.9).sin())
                };
                points = points.push(container(Space::new().width(10).height(10)).style(
                    move |_| iced::widget::container::Style {
                        background: Some(c(r.focus, k).into()),
                        border: Border::default().rounded(5),
                        ..Default::default()
                    },
                ));
            }
            container(
                column![
                    points,
                    text(crate::i18n::tr("Aperçu de la page…"))
                        .font(font)
                        .size(12)
                        .color(c(r.dim, 1.0)),
                ]
                .spacing(10)
                .align_x(Alignment::Center),
            )
            .width(CADRE.0)
            .height(CADRE.1)
            .center(Length::Fixed(CADRE.0))
            .into()
        } else if let Aperçu::Page(h) = &self.aperçu {
            container(
                iced::widget::image(h.clone())
                    .content_fit(iced::ContentFit::Contain)
                    .width(Length::Fill)
                    .height(Length::Fill),
            )
            .width(CADRE.0)
            .height(CADRE.1)
            .center(Length::Fixed(CADRE.0))
            .into()
        } else {
            // La feuille dessinée : le format à l'échelle, les pages posées
            // dessus.
            let (w, h) = feuille(&choix.format, choix.orientation, CADRE);
            let (cols, lignes) = grille(choix.par_feuille, choix.orientation.en_largeur());
            let mut grilleau = column![].spacing(4).height(Length::Fill);
            for _ in 0..lignes {
                let mut rang = row![].spacing(4).height(Length::Fill);
                for _ in 0..cols {
                    let mut traits = column![].spacing(4).padding(5);
                    for j in 0..4 {
                        traits = traits.push(
                            container(Space::new().height(3))
                                .width(Length::FillPortion(if j == 3 { 3 } else { 5 }))
                                .style(move |_| iced::widget::container::Style {
                                    background: Some(c(r.dim, 0.35).into()),
                                    border: Border::default().rounded(1),
                                    ..Default::default()
                                }),
                        );
                    }
                    rang = rang.push(
                        container(traits)
                            .width(Length::Fill)
                            .height(Length::Fill)
                            .style(move |_| iced::widget::container::Style {
                                background: Some(c(r.fg, 0.04).into()),
                                border: Border::default().rounded(2).width(1).color(c(r.edge, 0.5)),
                                ..Default::default()
                            }),
                    );
                }
                grilleau = grilleau.push(rang);
            }
            container(
                container(grilleau)
                    .padding(8)
                    .width(w)
                    .height(h)
                    .style(move |_| iced::widget::container::Style {
                        background: Some(c(r.fg, 0.06).into()),
                        border: Border::default().rounded(3).width(1).color(c(r.edge, 1.0)),
                        ..Default::default()
                    }),
            )
            .width(CADRE.0)
            .height(CADRE.1)
            .center(Length::Fixed(CADRE.0))
            .into()
        };
        let mut col = column![
            haut,
            text(légende(choix))
                .font(font)
                .size(12)
                .color(c(r.dim, 1.0))
                .width(CADRE.0)
                .align_x(Alignment::Center),
        ]
        .spacing(10)
        .width(CADRE.0);
        if let Aperçu::Indisponible(pourquoi) = &self.aperçu {
            col = col.push(
                text(pourquoi.clone())
                    .font(font)
                    .size(12)
                    .color(c(r.warning, 1.0))
                    .width(CADRE.0)
                    .align_x(Alignment::Center),
            );
        }
        col.into()
    }
}

/// Une boîte d'exemple (la scène `impression` de `hyprdesk preview`) : une
/// file au salon, recto verso et couleur, deux exemplaires ; sans CUPS, la
/// boîte qui le dit.
pub(crate) fn exemple(look: Look, sans_cups: bool) -> Boîte {
    use std::collections::HashMap;
    let mut a = HashMap::new();
    for (k, g, v) in [
        ("printer-info", "textWithoutLanguage", "Imprimante du salon"),
        ("printer-location", "textWithoutLanguage", "Salon"),
        (
            "media-supported",
            "1setOf keyword",
            "iso_a4_210x297mm,iso_a5_148x210mm,na_letter_8.5x11in,iso_dl_110x220mm",
        ),
        ("media-default", "keyword", "iso_a4_210x297mm"),
        (
            "sides-supported",
            "1setOf keyword",
            "one-sided,two-sided-long-edge,two-sided-short-edge",
        ),
        (
            "print-color-mode-supported",
            "1setOf keyword",
            "monochrome,color",
        ),
        ("copies-supported", "rangeOfInteger", "1-99"),
        ("number-up-supported", "1setOf integer", "1,2,4,6,9,16"),
    ] {
        a.insert(k.to_string(), (g.to_string(), v.to_string()));
    }
    let p = crate::cups::lire_imprimante("Salon", &a);
    let cups = if sans_cups {
        Cups {
            état: État::Absent(crate::cups::LP),
            imprimantes: Vec::new(),
            défaut: None,
        }
    } else {
        Cups {
            état: État::Prêt,
            défaut: Some(p.nom.clone()),
            imprimantes: vec![p],
        }
    };
    let options = Options {
        page_actuelle: true,
        ..Options::default()
    };
    let mut départ = pi::choix_de_départ(
        &HashMap::new(),
        &HashMap::new(),
        &cups.imprimantes,
        cups.défaut.as_deref(),
        &options,
    );
    if let Some(c) = départ.as_mut() {
        c.copies = 2;
        c.recto_verso = RectoVerso::BordLong;
        c.par_feuille = 2;
    }
    Boîte::new(look, "Facture-2026-11.pdf".into(), cups, départ, options)
}

#[to_layer_message(multi)]
#[derive(Debug, Clone)]
enum MImpression {
    A(Action),
    Échap,
    Entrée,
    Rendu(u64, Option<u32>, Result<Vec<u8>, String>),
    Veille,
    Closed(iced::window::Id),
}

struct Dialogue {
    boîte: Boîte,
    décision: Arc<Mutex<Option<Option<Choix>>>>,
    abandon: Arc<AtomicBool>,
    win: Option<iced::window::Id>,
}

impl Dialogue {
    fn décider(&mut self, d: Option<Choix>) -> Task<MImpression> {
        *self.décision.lock().unwrap_or_else(|e| e.into_inner()) = Some(d);
        iced::exit()
    }

    fn update(&mut self, msg: MImpression) -> Task<MImpression> {
        let a = match msg {
            MImpression::A(a) => a,
            MImpression::Échap => Action::Annuler,
            MImpression::Entrée => Action::Imprimer,
            MImpression::Rendu(n, total, page) => {
                self.boîte.rendu_reçu(n, total, page);
                return Task::none();
            }
            MImpression::Veille => {
                if self.abandon.load(Ordering::SeqCst) {
                    return iced::exit();
                }
                self.boîte.veille(Instant::now());
                return Task::none();
            }
            MImpression::Closed(id) => {
                // Fermée par le compositeur : annulée.
                return if self.win == Some(id) {
                    self.décider(None)
                } else {
                    Task::none()
                };
            }
            _ => return Task::none(),
        };
        match self.boîte.update(a) {
            Some(Décision::Imprimer(c)) => self.décider(Some(c)),
            Some(Décision::Annuler) => self.décider(None),
            None => Task::none(),
        }
    }

    fn view(&self, id: iced::window::Id) -> Element<'_, MImpression> {
        if self.win != Some(id) {
            return Space::new().into();
        }
        self.boîte.view(Instant::now()).map(MImpression::A)
    }
}

/// La boîte bloquante : `Some(Some(choix))`, `Some(None)` annulée, `None`
/// si elle n'a pas pu s'ouvrir ou que la demande a été abandonnée.
fn bloquant(e: Entrée, abandon: Arc<AtomicBool>) -> Option<Option<Choix>> {
    let décision: Arc<Mutex<Option<Option<Choix>>>> = Default::default();
    let d = décision.clone();
    préparer(&titre_fenêtre(), TAILLE, &e.qui);
    let Entrée {
        titre,
        cups,
        départ,
        options,
        fichier,
        qui,
    } = e;
    let r = daemon(
        move || {
            let win = iced::window::Id::unique();
            let mut boîte = Boîte::new(
                look(),
                titre.clone(),
                cups.clone(),
                départ.clone(),
                options.clone(),
            );
            let mut tâches = vec![Task::done(MImpression::NewBaseWindow {
                settings: portal_fenetre::réglages(&titre_fenêtre(), TAILLE, &qui.parent),
                id: win,
            })];
            // `Print` sans jeton : la première page du fichier reçu.
            if let Some(f) = fichier.clone()
                && cups.état == État::Prêt
            {
                let n = boîte.rendus.commence(ql::Étape::Conversion, Instant::now());
                tâches.push(Task::perform(
                    async move {
                        tokio::task::spawn_blocking(move || rendre(&f))
                            .await
                            .unwrap_or_else(|e| (None, Err(e.to_string())))
                    },
                    move |(total, page)| MImpression::Rendu(n, total, page),
                ));
            }
            let dlg = Dialogue {
                boîte,
                décision: décision.clone(),
                abandon: abandon.clone(),
                win: Some(win),
            };
            (dlg, Task::batch(tâches))
        },
        || NAMESPACE.to_string(),
        Dialogue::update,
        Dialogue::view,
    )
    .title(|d: &Dialogue, id| (d.win == Some(id)).then(titre_fenêtre))
    .subscription(|_d| {
        iced::Subscription::batch([
            iced::window::close_events().map(MImpression::Closed),
            iced::event::listen_with(|e, statut, _| {
                match crate::portal_carte::touche(e)? {
                    crate::portal_carte::Touche::Échap => Some(MImpression::Échap),
                    // Entrée imprime, sauf quand un champ l'a prise.
                    crate::portal_carte::Touche::Entrée
                        if statut == iced::event::Status::Ignored =>
                    {
                        Some(MImpression::Entrée)
                    }
                    _ => None,
                }
            }),
            iced::time::every(VEILLE).map(|_| MImpression::Veille),
        ])
    })
    .style(|_, _| iced::theme::Style {
        background_color: Color::TRANSPARENT,
        text_color: Color::WHITE,
    })
    .settings(Settings {
        fonts: crate::fonts::bundled(),
        default_font: crate::fonts::DEFAULT,
        layer_settings: LayerShellSettings {
            start_mode: StartMode::Background,
            ..Default::default()
        },
        ..Default::default()
    });
    if let Err(e) = r.run() {
        tracing::warn!("portail print : boîte non ouverte : {e}");
    }
    d.lock().unwrap_or_else(|e| e.into_inner()).take()
}

/// Ouvre la boîte d'impression et attend : `Some(Some(choix))` imprimer,
/// `Some(None)` annulée (bouton, Échap, fenêtre fermée), `None` la demande
/// abandonnée (`fini`) ou la boîte impossible à ouvrir.
pub async fn montrer(e: Entrée, fini: Fermeture) -> Option<Option<Choix>> {
    let (tx, rx) = tokio::sync::oneshot::channel();
    let abandon = Arc::new(AtomicBool::new(false));
    let a = abandon.clone();
    std::thread::spawn(move || {
        let _ = tx.send(bloquant(e, a));
    });
    let mut rx = rx;
    tokio::select! {
        r = &mut rx => r.ok().flatten(),
        () = fini => {
            abandon.store(true, Ordering::SeqCst);
            let _ = rx.await;
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    fn look_d_essai() -> Look {
        Look {
            fg: Rgba(230, 230, 230, 255),
            bg: Rgba(30, 30, 30, 255),
            accent: Rgba(80, 140, 255, 255),
            font: iced::Font::DEFAULT,
            title_font: iced::Font::DEFAULT,
        }
    }

    fn file(nom: &str, côtés: &str, couleurs: &str, par_feuille: &str) -> Imprimante {
        let mut a = HashMap::new();
        for (k, g, v) in [
            ("printer-info", "textWithoutLanguage", nom),
            (
                "media-supported",
                "1setOf keyword",
                "iso_a4_210x297mm,iso_a5_148x210mm,na_letter_8.5x11in",
            ),
            ("media-default", "keyword", "iso_a4_210x297mm"),
            ("sides-supported", "1setOf keyword", côtés),
            ("print-color-mode-supported", "1setOf keyword", couleurs),
            ("copies-supported", "rangeOfInteger", "1-3"),
            ("number-up-supported", "1setOf integer", par_feuille),
        ] {
            a.insert(k.to_string(), (g.to_string(), v.to_string()));
        }
        crate::cups::lire_imprimante(nom, &a)
    }

    fn salon() -> Imprimante {
        file(
            "Salon",
            "one-sided,two-sided-long-edge,two-sided-short-edge",
            "monochrome,color",
            "1,2,4",
        )
    }

    /// Comme HP-Tango sur le poste : recto seul, couleur au choix.
    fn bureau() -> Imprimante {
        file("Bureau", "one-sided", "monochrome", "1")
    }

    fn boîte(imprimantes: Vec<Imprimante>, options: Options) -> Boîte {
        let cups = Cups {
            état: if imprimantes.is_empty() {
                État::SansImprimante
            } else {
                État::Prêt
            },
            défaut: imprimantes.first().map(|p| p.nom.clone()),
            imprimantes,
        };
        let départ = pi::choix_de_départ(
            &HashMap::new(),
            &HashMap::new(),
            &cups.imprimantes,
            cups.défaut.as_deref(),
            &options,
        );
        Boîte::new(look_d_essai(), "Facture".into(), cups, départ, options)
    }

    fn nommé(v: &str) -> Nommé {
        Nommé {
            valeur: v.into(),
            libellé: v.into(),
        }
    }

    /// Les contrôles suivent la file : recto verso, couleur et pages par
    /// feuille seulement si elle les sait faire ; page actuelle et sélection
    /// seulement si l'application les a.
    #[test]
    fn contrôles_selon_la_file() {
        let k = contrôles(&salon(), &Options::default());
        assert!(k.recto_verso && k.couleur);
        assert_eq!(k.par_feuille, vec![1, 2, 4]);
        assert!(!k.page_actuelle && !k.sélection);
        assert_eq!(k.copies_max, 3);
        let o = Options {
            page_actuelle: true,
            sélection: true,
            ..Options::default()
        };
        let k = contrôles(&bureau(), &o);
        assert!(!k.recto_verso && !k.couleur);
        assert!(k.par_feuille.is_empty());
        assert!(k.page_actuelle && k.sélection);
    }

    /// Une plage illisible, vide ou au-delà du document n'imprime pas ; une
    /// plage qui dépasse est coupée à la dernière page.
    #[test]
    fn plage_invalide_refusée() {
        assert_eq!(plage_saisie("", None), Err(PlageFautive::Vide));
        assert_eq!(plage_saisie("3-1", None), Err(PlageFautive::Illisible));
        assert_eq!(plage_saisie("0", None), Err(PlageFautive::Illisible));
        assert_eq!(plage_saisie("a", None), Err(PlageFautive::Illisible));
        assert_eq!(plage_saisie("1-3, 5", None), Ok(vec![(1, 3), (5, 5)]));
        assert_eq!(
            plage_saisie("5", Some(4)),
            Err(PlageFautive::AuDelà { total: 4 })
        );
        assert_eq!(plage_saisie("2-9", Some(4)), Ok(vec![(2, 4)]));
        for e in [
            PlageFautive::Vide,
            PlageFautive::Illisible,
            PlageFautive::AuDelà { total: 4 },
        ] {
            assert!(!e.texte().is_empty());
        }
        let mut b = boîte(vec![salon()], Options::default());
        assert!(b.update(Action::Mode(Mode::Plages)).is_none());
        // Vide : « Imprimer » refusé.
        assert_eq!(b.update(Action::Imprimer), None);
        b.update(Action::Plage("4-2".into()));
        assert!(b.choix_final().is_none());
        b.update(Action::Plage("1-3, 5".into()));
        match b.update(Action::Imprimer) {
            Some(Décision::Imprimer(c)) => {
                assert_eq!(c.pages, Pages::Plages(vec![(1, 3), (5, 5)]))
            }
            d => panic!("{d:?}"),
        }
        // Le nombre de pages connu (Print sans jeton) borne la plage, et la
        // propose en entier.
        let mut b = boîte(vec![salon()], Options::default());
        b.total = Some(4);
        b.update(Action::Mode(Mode::Plages));
        assert_eq!(b.plage, "1-4");
        b.update(Action::Plage("6".into()));
        assert!(b.choix_final().is_none());
    }

    /// Changer de file adapte le choix (recto verso retiré, copies bornées),
    /// les réglages hors de la file sont refusés, les copies bornées.
    #[test]
    fn choix_adapté_à_la_file() {
        let mut b = boîte(vec![salon(), bureau()], Options::default());
        b.update(Action::RectoVerso(RectoVerso::BordCourt));
        b.update(Action::ParFeuille(4));
        b.update(Action::Couleur(false));
        b.update(Action::Format(nommé("iso_a5_148x210mm")));
        for _ in 0..5 {
            b.update(Action::Copies(1));
        }
        let c = b.choix.clone().unwrap();
        assert_eq!(c.recto_verso, RectoVerso::BordCourt);
        assert_eq!(c.par_feuille, 4);
        assert!(!c.couleur);
        assert_eq!(c.format.pwg, "iso_a5_148x210mm");
        assert_eq!(c.copies, 3);
        b.update(Action::Copies(-1));
        assert_eq!(b.choix.as_ref().unwrap().copies, 2);
        // Pages par feuille inconnues, format inconnu : rien ne change.
        b.update(Action::ParFeuille(7));
        b.update(Action::Format(nommé("iso_a0_841x1189mm")));
        assert_eq!(b.choix.as_ref().unwrap().par_feuille, 4);
        assert_eq!(b.choix.as_ref().unwrap().format.pwg, "iso_a5_148x210mm");
        // Vers le bureau : recto seul, une page par feuille.
        b.update(Action::Imprimante(nommé("Bureau")));
        let c = b.choix.clone().unwrap();
        assert_eq!(c.imprimante, "Bureau");
        assert_eq!(c.recto_verso, RectoVerso::Recto);
        assert_eq!(c.par_feuille, 1);
        assert_eq!(c.format.pwg, "iso_a5_148x210mm");
        b.update(Action::RectoVerso(RectoVerso::BordLong));
        assert_eq!(b.choix.as_ref().unwrap().recto_verso, RectoVerso::Recto);
        // Une file inconnue : le choix reste.
        b.update(Action::Imprimante(nommé("Ailleurs")));
        assert_eq!(b.choix.as_ref().unwrap().imprimante, "Bureau");
        // Page actuelle sans `has_current_page` : toutes les pages.
        b.update(Action::Mode(Mode::Actuelle));
        assert_eq!(b.choix_final().unwrap().pages, Pages::Toutes);
    }

    /// Sans CUPS, ou une file qui refuse les travaux : rien ne s'imprime,
    /// seul Annuler ferme la boîte.
    #[test]
    fn sans_cups_seul_annuler() {
        let mut b = boîte(Vec::new(), Options::default());
        assert!(b.choix.is_none());
        assert_eq!(b.update(Action::Imprimer), None);
        assert_eq!(b.update(Action::Copies(1)), None);
        assert_eq!(b.update(Action::Annuler), Some(Décision::Annuler));
        let mut p = salon();
        p.accepte = false;
        let mut b = boîte(vec![p], Options::default());
        assert_eq!(b.update(Action::Imprimer), None);
        // Les deux boîtes se dessinent.
        let _ = b.view(Instant::now());
        let _ = boîte(Vec::new(), Options::default()).view(Instant::now());
        let _ = exemple(look_d_essai(), false).view(Instant::now());
        let _ = exemple(look_d_essai(), true).view(Instant::now());
    }

    /// La feuille dessinée garde les proportions du format, dans son
    /// orientation ; les pages par feuille en grille.
    #[test]
    fn feuille_et_grille() {
        let a4 = pi::a4();
        let (w, h) = feuille(&a4, Orientation::Portrait, (220.0, 290.0));
        assert!((h - 290.0).abs() < 0.01 && (w / h - 210.0 / 297.0).abs() < 0.001);
        let (w, h) = feuille(&a4, Orientation::Paysage, (220.0, 290.0));
        assert!((w - 220.0).abs() < 0.01 && (h / w - 210.0 / 297.0).abs() < 0.001);
        assert_eq!(grille(1, false), (1, 1));
        assert_eq!(grille(2, false), (1, 2));
        assert_eq!(grille(2, true), (2, 1));
        assert_eq!(grille(6, false), (2, 3));
        assert_eq!(grille(16, true), (4, 4));
        assert_eq!(grille(5, false), (3, 2));
        let mut c = boîte(vec![salon()], Options::default()).choix.unwrap();
        assert_eq!(légende(&c), "A4, portrait");
        c.recto_verso = RectoVerso::BordLong;
        c.par_feuille = 2;
        c.orientation = Orientation::PaysageInversé;
        assert_eq!(
            légende(&c),
            "A4, paysage · recto verso, bord long · 2 pages par feuille"
        );
    }

    /// Un vrai PDF d'une page, rendu par les outils du poste quand ils sont
    /// là : le nombre de pages, un PNG, rien laissé à côté du fichier.
    #[test]
    fn rendu_réel_de_la_première_page() {
        if !crate::launch::executable("pdftoppm") || !crate::launch::executable("pdfinfo") {
            return;
        }
        let base =
            std::env::temp_dir().join(format!("hyprdesk-print-apercu-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&base).unwrap();
        let objets = [
            "<< /Type /Catalog /Pages 2 0 R >>",
            "<< /Type /Pages /Kids [3 0 R] /Count 1 >>",
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 595 842] >>",
        ];
        let mut pdf = b"%PDF-1.4\n".to_vec();
        let mut positions = Vec::new();
        for (i, o) in objets.iter().enumerate() {
            positions.push(pdf.len());
            pdf.extend_from_slice(format!("{} 0 obj\n{o}\nendobj\n", i + 1).as_bytes());
        }
        let xref = pdf.len();
        pdf.extend_from_slice(
            format!("xref\n0 {}\n0000000000 65535 f \n", objets.len() + 1).as_bytes(),
        );
        for p in positions {
            pdf.extend_from_slice(format!("{p:010} 00000 n \n").as_bytes());
        }
        pdf.extend_from_slice(
            format!(
                "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n",
                objets.len() + 1
            )
            .as_bytes(),
        );
        let f = base.join("4242-1");
        std::fs::write(&f, &pdf).unwrap();
        let (total, page) = rendre(&f);
        assert_eq!(total, Some(1));
        let png = page.unwrap();
        assert_eq!(&png[..8], b"\x89PNG\r\n\x1a\n");
        // Seul le fichier reçu reste (le bus l'efface ensuite).
        assert_eq!(std::fs::read_dir(&base).unwrap().count(), 1);
        // Un fichier qui n'est pas un PDF : dit, rien laissé non plus.
        std::fs::write(&f, b"pas un pdf").unwrap();
        let (_, page) = rendre(&f);
        assert!(page.is_err());
        assert_eq!(std::fs::read_dir(&base).unwrap().count(), 1);
        let _ = std::fs::remove_dir_all(&base);
    }

    /// La première page par pdftoppm, dans un seul fichier ; un rendu
    /// périmé (abandonné au délai) est ignoré.
    #[test]
    fn aperçu_de_la_première_page() {
        let (p, a) = commande_aperçu(Path::new("/r/doc"), Path::new("/r/doc-apercu"));
        assert_eq!(p, "pdftoppm");
        let a: Vec<String> = a.iter().map(|x| x.to_string_lossy().into_owned()).collect();
        assert_eq!(
            a,
            [
                "-png",
                "-singlefile",
                "-f",
                "1",
                "-l",
                "1",
                "-scale-to",
                "600",
                "/r/doc",
                "/r/doc-apercu"
            ]
        );
        let mut b = boîte(vec![salon()], Options::default());
        let t0 = Instant::now();
        let n = b.rendus.commence(ql::Étape::Conversion, t0);
        assert!(b.rendus.indicateur(t0 + ql::RENDU_SEUIL).is_some());
        // Abandonné au délai : la feuille dessinée, et pourquoi.
        b.veille(t0 + ql::RENDU_DÉLAI);
        assert!(matches!(b.aperçu, Aperçu::Indisponible(_)));
        b.rendu_reçu(n, Some(3), Ok(vec![1, 2, 3]));
        assert!(matches!(b.aperçu, Aperçu::Indisponible(_)));
        assert_eq!(b.total, None);
        // Un rendu attendu : la page et le nombre de pages.
        let n = b.rendus.commence(ql::Étape::Conversion, t0);
        b.rendu_reçu(n, Some(3), Err("illisible".into()));
        assert_eq!(b.total, Some(3));
        assert!(matches!(&b.aperçu, Aperçu::Indisponible(e) if e == "illisible"));
    }
}
