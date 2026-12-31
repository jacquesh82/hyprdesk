//! Vues : barre de recherche, navigation latérale, page, bandeau d'état.

use std::time::Duration;

use hyprdesk_store::langue::{nombre, t, tf};
use iced::widget::{
    Space, button, column, container, image, row, scrollable, svg, text, text_input,
};
use iced::{Alignment, Color, Element, Fill, Font, Length, font};
use wonderful_iced::{Look, appear, layer, skeleton};

use super::grille::{self, CARTE_MIN, ECART, PAS_CARTE, PAS_LIGNE};
use super::{App, Arrivee, Carte, Defilement, EtatCarte, Message, Page, RECHERCHE, Rubrique};

type El<'a> = Element<'a, Message>;

const NAV_LARGE: f32 = 232.0;
const NAV_COMPACTE: f32 = 88.0;
const MARGE: f32 = 24.0;
/// Hauteur estimée de l'en-tête de page, au-dessus d'une grille.
const ENTETE: f32 = 150.0;
const RACCOURCI: &str = "Ctrl+K";
/// Paquets montrés au plus dans les résultats d'une recherche.
const MAX_LIGNES: usize = 200;
/// Retard d'une carte sur sa voisine, à leur arrivée.
const CASCADE: Duration = Duration::from_millis(45);
/// Sans flou : il se recalcule à chaque image, trop cher pour quinze cartes.
const DEPART: Look = Look {
    blur: 0.0,
    ..Look::AWAY
};

fn gras() -> Font {
    Font {
        weight: font::Weight::Semibold,
        ..Font::with_name("Mindlog")
    }
}

pub fn vue(app: &App) -> El<'_> {
    let d = &app.design;
    let corps = row![navigation(app), contenu(app)].height(Fill);
    let fond = d.fond;
    container(column![barre(app), corps, bandeau(app)])
        .width(Fill)
        .height(Fill)
        .style(move |_| container::Style {
            background: Some(fond.into()),
            ..Default::default()
        })
        .into()
}

fn barre(app: &App) -> El<'_> {
    let d = &app.design;
    let champ = text_input(t("Rechercher applications et paquets…"), &app.recherche)
        .id(RECHERCHE)
        .on_input(Message::Recherche)
        .padding([8, 12])
        .size(15)
        .style(d.recherche());
    let reglages = button(text(Page::Parametres.symbole()).size(18))
        .padding([4, 10])
        .style(d.entree(app.page == Page::Parametres))
        .on_press(Message::Page(Page::Parametres));
    container(
        row![
            text(hyprdesk_store::NOM).size(18).font(gras()),
            champ,
            text(RACCOURCI).size(12).color(d.discret),
            d.voile(reglages, 8.0),
        ]
        .spacing(14)
        .align_y(Alignment::Center),
    )
    .padding([10, 16])
    .style(d.navigation())
    .into()
}

fn navigation(app: &App) -> El<'_> {
    let d = &app.design;
    let compacte = app.compacte();
    let maj = app.donnees.as_ref().map_or(0, |x| x.mises_a_jour.len());
    let mut col = column![].spacing(2).padding([12, 10]);
    let mut rubrique = None;
    for p in Page::TOUTES {
        if rubrique != Some(p.rubrique()) {
            rubrique = Some(p.rubrique());
            if !compacte {
                col = col.push(
                    container(text(p.rubrique().nom()).size(11).color(d.discret)).padding([10, 8]),
                );
            } else if p.rubrique() != Rubrique::Decouvrir {
                col = col.push(Space::new().height(10));
            }
        }
        let choisie = app.page == p && app.recherche.is_empty();
        let nom = text(p.nom()).size(if compacte { 11 } else { 14 });
        let nom = if choisie { nom.font(gras()) } else { nom };
        let contenu: El<'_> = if compacte {
            column![text(p.symbole()).size(18), nom]
                .align_x(Alignment::Center)
                .spacing(2)
                .width(Fill)
                .into()
        } else {
            let mut r = row![nom, Space::new().width(Fill)].align_y(Alignment::Center);
            if p == Page::MisesAJour && maj > 0 {
                r = r.push(
                    container(text(maj.to_string()).size(12))
                        .padding([1, 8])
                        .style(d.pastille(d.accent)),
                );
            }
            r.into()
        };
        let entree = button(contenu)
            .width(Fill)
            .padding(if compacte { [6, 4] } else { [7, 10] })
            .style(d.entree(choisie))
            .on_press(Message::Page(p));
        col = col.push(d.voile(entree, 8.0));
    }
    container(scrollable(col).height(Fill))
        .width(if compacte { NAV_COMPACTE } else { NAV_LARGE })
        .height(Fill)
        .style(d.navigation())
        .into()
}

fn bandeau(app: &App) -> El<'_> {
    let d = &app.design;
    let systeme = app
        .detection
        .as_ref()
        .map(|det| {
            let os = det
                .os
                .as_ref()
                .and_then(|o| o.name.clone().or(o.id.clone()))
                .unwrap_or_default();
            format!("{os} · {}", det.arch)
        })
        .unwrap_or_default();
    let etat = match &app.donnees {
        None => t("Chargement…").to_string(),
        Some(x) => format!(
            "{} · {}",
            nombre(
                x.applications().count(),
                t("{} application"),
                t("{} applications"),
            ),
            nombre(x.cartes.len(), t("{} paquet"), t("{} paquets")),
        ),
    };
    let droite: El<'_> = if app.demo() {
        container(text(t("Démonstration : données fictives")).size(12))
            .padding([1, 10])
            .style(d.pastille(d.alerte))
            .into()
    } else if app.registre.est_vide() {
        text(t("Aucun back-end actif")).size(12).into()
    } else {
        Space::new().into()
    };
    container(
        row![
            text(systeme).size(12),
            Space::new().width(Fill),
            text(etat).size(12),
            Space::new().width(Fill),
            droite,
        ]
        .align_y(Alignment::Center),
    )
    .padding([6, 16])
    .style(d.bandeau())
    .into()
}

/// Largeur utile du contenu (pour les colonnes de la grille).
fn largeur_contenu(app: &App) -> f32 {
    let nav = if app.compacte() {
        NAV_COMPACTE
    } else {
        NAV_LARGE
    };
    (app.taille.width - nav - 2.0 * MARGE - 14.0).max(CARTE_MIN)
}

fn contenu(app: &App) -> El<'_> {
    let page: El<'_> = if !app.recherche.trim().is_empty() {
        recherche(app)
    } else {
        match app.page {
            Page::Accueil => accueil(app),
            Page::Applications => applications(app),
            Page::Categories => categories(app),
            Page::Installees => installees(app),
            Page::MisesAJour => mises_a_jour(app),
            Page::Operations => operations(app),
            Page::Paquets => paquets(app),
            Page::Sources => sources(app),
            Page::Parametres => parametres(app),
            Page::Diagnostics => diagnostics(app),
        }
    };
    scrollable(container(page).padding(MARGE).width(Fill))
        .on_scroll(|vp| {
            Message::Defile(Defilement {
                offset: vp.absolute_offset().y,
                hauteur: vp.bounds().height,
            })
        })
        .width(Fill)
        .height(Fill)
        .into()
}

fn entete<'a>(app: &App, titre: &'a str, sous_titre: &'a str) -> El<'a> {
    column![
        text(titre).size(28).font(gras()),
        text(sous_titre).size(14).color(app.design.discret),
    ]
    .spacing(4)
    .into()
}

/// Avis en tête de page : back-ends absents, démonstration, erreurs de
/// lecture. Seulement quand il y a lieu.
fn avis(app: &App) -> Option<El<'_>> {
    let d = &app.design;
    let mut col = column![].spacing(8);
    let mut vide = true;
    if app.registre.est_vide() {
        vide = false;
        col = col.push(
            container(
                row![
                    text(t(
                        "Aucun back-end n'est actif : pacman, Flatpak et AppImage arrivent l'un après l'autre. La page Diagnostics dit ce qui a été détecté."
                    ))
                    .size(14)
                    .width(Fill),
                    puce(app, t("Diagnostics"), false, Message::Page(Page::Diagnostics)),
                ]
                .spacing(12)
                .align_y(Alignment::Center),
            )
            .padding([10, 14])
            .style(d.avis(d.accent)),
        );
    }
    if app.demo() {
        vide = false;
        col = col.push(
            container(text(t(
                "Démonstration : données fictives, aucune opération réelle. Rien n'est installé ni retiré.",
            )).size(14))
            .padding([10, 14])
            .width(Fill)
            .style(d.avis(d.alerte)),
        );
    }
    if let Some(x) = &app.donnees {
        for (b, e) in &x.erreurs {
            vide = false;
            col = col.push(
                container(text(format!("{} : {e}", b.nom())).size(14))
                    .padding([10, 14])
                    .width(Fill)
                    .style(d.avis(d.danger)),
            );
        }
    }
    (!vide).then(|| col.into())
}

/// Puce : filtre choisi ou non, ou petite action.
fn puce<'a>(app: &App, nom: impl text::IntoFragment<'a>, choisie: bool, m: Message) -> El<'a> {
    let b = button(text(nom).size(13))
        .padding([5, 14])
        .style(app.design.puce(choisie))
        .on_press(m);
    app.design.voile(b, 999.0)
}

fn page<'a>(app: &'a App, titre: &'a str, sous_titre: &'a str, corps: El<'a>) -> El<'a> {
    let mut col = column![entete(app, titre, sous_titre)].spacing(18);
    if let Some(a) = avis(app) {
        col = col.push(a);
    }
    col.push(corps).into()
}

// ---------------------------------------------------------------------------
// Cartes

fn icone<'a>(app: &App, c: &Carte, taille: f32) -> El<'a> {
    match &c.icone {
        Some(p) if p.extension().is_some_and(|e| e == "svg") => svg(svg::Handle::from_path(p))
            .width(taille)
            .height(taille)
            .into(),
        Some(p) => image(image::Handle::from_path(p))
            .width(taille)
            .height(taille)
            .into(),
        None => {
            let d = &app.design;
            let (a, sa) = (d.accent, d.sur_accent);
            container(
                text(super::icones::initiale(&c.nom))
                    .size(taille * 0.45)
                    .font(gras())
                    .color(sa),
            )
            .center(taille)
            .style(move |_| container::Style {
                background: Some(a.into()),
                border: iced::Border {
                    radius: (taille * 0.22).into(),
                    ..Default::default()
                },
                ..Default::default()
            })
            .into()
        }
    }
}

/// Nom d'un paquet dans un tableau ; l'identifiant seulement s'il diffère.
fn nom_paquet(c: &Carte) -> String {
    if c.nom == c.id_natif {
        c.nom.clone()
    } else {
        format!("{} ({})", c.nom, c.id_natif)
    }
}

/// Résumé tenu sur deux lignes environ.
fn resume(s: &str, largeur: f32) -> String {
    let max = ((largeur - 90.0) / 7.0 * 2.0).max(30.0) as usize;
    if s.chars().count() <= max {
        s.to_string()
    } else {
        let mut r: String = s.chars().take(max.saturating_sub(1)).collect();
        r.push('…');
        r
    }
}

fn carte<'a>(app: &App, c: &'a Carte, largeur: f32) -> El<'a> {
    let d = &app.design;
    let couleur = match c.etat {
        EtatCarte::MiseAJour => d.accent,
        EtatCarte::Installee => d.succes,
        EtatCarte::Disponible => d.discret,
    };
    let source = container(text(c.backend.nom()).size(11))
        .padding([1, 8])
        .style(d.pastille(d.discret));
    container(
        row![
            icone(app, c, 48.0),
            column![
                text(&c.nom)
                    .size(16)
                    .font(gras())
                    .wrapping(text::Wrapping::None),
                text(resume(&c.resume, largeur))
                    .size(13)
                    .color(d.discret)
                    .height(36),
                row![
                    source,
                    Space::new().width(Fill),
                    text(c.etat.court())
                        .size(12)
                        .color(couleur)
                        .wrapping(text::Wrapping::None)
                ]
                .align_y(Alignment::Center),
            ]
            .spacing(4),
        ]
        .spacing(12),
    )
    .padding(12)
    .width(Fill)
    .height(PAS_CARTE - ECART)
    .style(d.carte())
    .into()
}

fn squelettes(app: &App, n: usize) -> El<'_> {
    let cols = grille::colonnes(largeur_contenu(app));
    let mut col = column![].spacing(ECART);
    for _ in 0..n.div_ceil(cols) {
        let mut r = row![].spacing(ECART);
        for _ in 0..cols {
            r = r.push(
                skeleton(Fill, PAS_CARTE - ECART)
                    .radius(12.0)
                    .color(app.design.encre),
            );
        }
        col = col.push(r);
    }
    col.into()
}

/// Grille virtualisée de cartes.
fn grille_cartes<'a>(app: &'a App, cartes: Vec<&'a Carte>, decalage: f32) -> El<'a> {
    let largeur = largeur_contenu(app);
    let cols = grille::colonnes(largeur);
    let largeur_carte = (largeur - ECART * (cols as f32 - 1.0)) / cols as f32;
    let rangs = cartes.len().div_ceil(cols);
    let hauteur = if app.defilement.hauteur > 0.0 {
        app.defilement.hauteur
    } else {
        app.taille.height
    };
    let vis = grille::visibles(rangs, PAS_CARTE, app.defilement.offset - decalage, hauteur);
    let mut col = column![Space::new().height(vis.start as f32 * PAS_CARTE)];
    for i in vis.clone() {
        let mut r = row![].spacing(ECART);
        for j in 0..cols {
            let place: El<'_> = match cartes.get(i * cols + j) {
                Some(c) => {
                    let c = carte(app, c, largeur_carte);
                    if app.arrivee == Arrivee::EnCours {
                        // En diagonale, depuis le haut à gauche.
                        appear(c)
                            .from(DEPART)
                            .delay(CASCADE * (i + j) as u32)
                            .into()
                    } else {
                        layer(c).into()
                    }
                }
                None => Space::new().width(Fill).into(),
            };
            r = r.push(place);
        }
        col = col.push(container(r).height(PAS_CARTE));
    }
    col.push(Space::new().height((rangs - vis.end) as f32 * PAS_CARTE))
        .into()
}

fn rien<'a>(app: &App, titre: &'a str, detail: &'a str) -> El<'a> {
    container(
        column![
            text(titre).size(18).font(gras()),
            text(detail).size(14).color(app.design.discret),
        ]
        .spacing(6)
        .align_x(Alignment::Center),
    )
    .padding(40)
    .width(Fill)
    .center_x(Fill)
    .into()
}

// ---------------------------------------------------------------------------
// Pages

fn accueil(app: &App) -> El<'_> {
    let corps: El<'_> = match &app.donnees {
        None => squelettes(app, 6),
        Some(x) => {
            let mut col = column![].spacing(14);
            let maj: Vec<&Carte> = x
                .applications()
                .filter(|c| c.etat == EtatCarte::MiseAJour)
                .collect();
            // Rubriques sans données omises.
            if !maj.is_empty() {
                col = col
                    .push(text(t("Mises à jour disponibles")).size(18).font(gras()))
                    .push(grille_cartes(app, maj, f32::MAX));
            }
            let apps: Vec<&Carte> = x.applications().collect();
            if !apps.is_empty() {
                col = col
                    .push(text(t("Applications")).size(18).font(gras()))
                    .push(grille_cartes(app, apps, ENTETE + 160.0));
            }
            col.into()
        }
    };
    page(
        app,
        t("Découvrir"),
        t("Trouvez le logiciel adapté à votre environnement."),
        corps,
    )
}

fn applications(app: &App) -> El<'_> {
    let corps = match &app.donnees {
        None => squelettes(app, 9),
        Some(x) => {
            let v: Vec<&Carte> = x.applications().collect();
            if v.is_empty() {
                rien(
                    app,
                    t("Aucune application"),
                    t("Aucun back-end actif ne propose d'application."),
                )
            } else {
                grille_cartes(app, v, ENTETE)
            }
        }
    };
    page(
        app,
        t("Applications"),
        t("Toutes les applications des sources actives."),
        corps,
    )
}

fn categories(app: &App) -> El<'_> {
    let corps = match &app.donnees {
        None => squelettes(app, 6),
        Some(x) => {
            let toutes = app.categorie.is_none();
            let mut puces =
                row![puce(app, t("Toutes"), toutes, Message::Categorie(None))].spacing(8);
            for c in x.categories() {
                let choisie = app.categorie.as_deref() == Some(c.as_str());
                let nom = categorie(&c);
                puces = puces.push(puce(app, nom, choisie, Message::Categorie(Some(c))));
            }
            let v: Vec<&Carte> = x
                .applications()
                .filter(|c| {
                    app.categorie
                        .as_ref()
                        .is_none_or(|k| c.categories.contains(k))
                })
                .collect();
            column![puces.wrap(), grille_cartes(app, v, ENTETE + 50.0)]
                .spacing(16)
                .into()
        }
    };
    page(
        app,
        t("Catégories"),
        t("Les applications par catégorie FreeDesktop."),
        corps,
    )
}

/// Nom d'une catégorie FreeDesktop.
fn categorie(c: &str) -> String {
    t(match c {
        "AudioVideo" => "Multimédia",
        "Audio" => "Audio",
        "Video" => "Vidéo",
        "Development" => "Développement",
        "Education" => "Éducation",
        "Game" => "Jeux",
        "Graphics" => "Graphisme",
        "Network" => "Internet",
        "Office" => "Bureautique",
        "Science" => "Sciences",
        "Settings" => "Réglages",
        "System" => "Système",
        "Utility" => "Accessoires",
        autre => return autre.to_string(),
    })
    .to_string()
}

fn installees(app: &App) -> El<'_> {
    let corps = match &app.donnees {
        None => squelettes(app, 6),
        Some(x) => {
            let v: Vec<&Carte> = x
                .applications()
                .filter(|c| c.etat != EtatCarte::Disponible)
                .collect();
            if v.is_empty() {
                rien(
                    app,
                    t("Aucune application installée"),
                    t("Aucun back-end actif ne signale d'application installée."),
                )
            } else {
                grille_cartes(app, v, ENTETE)
            }
        }
    };
    page(
        app,
        t("Installées"),
        t("Ce que les back-ends actifs disent installé."),
        corps,
    )
}

fn ligne<'a>(app: &App, cellules: Vec<El<'a>>, en_tete: bool) -> El<'a> {
    let d = &app.design;
    let parts = [4, 2, 2, 2];
    let mut r = row![].spacing(12).align_y(Alignment::Center);
    for (c, p) in cellules.into_iter().zip(parts) {
        r = r.push(container(c).width(Length::FillPortion(p)));
    }
    let trait_ = d.trait_;
    container(r)
        .padding([0, 10])
        .height(PAS_LIGNE)
        .center_y(PAS_LIGNE)
        .style(move |_| container::Style {
            border: iced::Border {
                color: if en_tete {
                    trait_
                } else {
                    Color { a: 0.5, ..trait_ }
                },
                width: 0.0,
                radius: 0.0.into(),
            },
            ..Default::default()
        })
        .into()
}

fn cellule<'a>(s: impl text::IntoFragment<'a>, couleur: Option<Color>) -> El<'a> {
    let t = text(s).size(13).wrapping(text::Wrapping::None);
    match couleur {
        Some(c) => t.color(c).into(),
        None => t.into(),
    }
}

fn tableau_entete<'a>(app: &App, noms: [&'a str; 4]) -> El<'a> {
    let d = app.design.discret;
    ligne(
        app,
        noms.into_iter().map(|n| cellule(n, Some(d))).collect(),
        true,
    )
}

fn mises_a_jour(app: &App) -> El<'_> {
    let d = &app.design;
    let corps: El<'_> = match &app.donnees {
        None => squelettes(app, 3),
        Some(x) if x.mises_a_jour.is_empty() => rien(
            app,
            t("Tout est à jour"),
            t("Aucune mise à jour signalée par les back-ends actifs."),
        ),
        Some(x) => {
            let mut col = column![].spacing(4);
            let mut backends: Vec<_> = x
                .mises_a_jour
                .iter()
                .map(|(u, _)| u.package.backend)
                .collect();
            backends.dedup();
            for b in backends {
                let lignes: Vec<_> = x
                    .mises_a_jour
                    .iter()
                    .filter(|(u, _)| u.package.backend == b)
                    .collect();
                col = col.push(
                    text(format!(
                        "{} — {}",
                        b.nom(),
                        nombre(lignes.len(), t("{} mise à jour"), t("{} mises à jour"))
                    ))
                    .size(16)
                    .font(gras()),
                );
                col = col.push(tableau_entete(
                    app,
                    [
                        t("Nom"),
                        t("Version installée"),
                        t("Version proposée"),
                        t("Téléchargement"),
                    ],
                ));
                for (u, nom) in lignes {
                    col = col.push(ligne(
                        app,
                        vec![
                            cellule(nom.as_str(), None),
                            cellule(u.from.as_str(), Some(d.discret)),
                            cellule(u.to.as_str(), None),
                            cellule(
                                u.download_size
                                    .map(hyprdesk_store::erreur::taille)
                                    .unwrap_or_else(|| t("inconnu").into()),
                                Some(d.discret),
                            ),
                        ],
                        false,
                    ));
                }
            }
            col.into()
        }
    };
    page(
        app,
        t("Mises à jour"),
        t("Par back-end, versions installées et proposées."),
        corps,
    )
}

fn operations(app: &App) -> El<'_> {
    let n = app.donnees.as_ref().map_or(0, |x| x.operations);
    let corps = if n == 0 {
        rien(
            app,
            t("Aucune opération pour l'instant"),
            t("Les installations, suppressions et mises à jour s'afficheront ici."),
        )
    } else {
        rien(
            app,
            t("Historique"),
            t("Des opérations sont gardées dans l'historique."),
        )
    };
    page(
        app,
        t("Opérations"),
        t("En cours et passées, avec leur issue."),
        corps,
    )
}

fn paquets(app: &App) -> El<'_> {
    let d = &app.design;
    let corps: El<'_> = match &app.donnees {
        None => squelettes(app, 3),
        Some(x) if x.cartes.is_empty() => rien(
            app,
            t("Aucun paquet"),
            t("Aucun back-end actif ne propose de paquet."),
        ),
        Some(x) => {
            let hauteur = if app.defilement.hauteur > 0.0 {
                app.defilement.hauteur
            } else {
                app.taille.height
            };
            let vis = grille::visibles(
                x.cartes.len(),
                PAS_LIGNE,
                app.defilement.offset - ENTETE - PAS_LIGNE,
                hauteur,
            );
            let mut col = column![
                tableau_entete(app, [t("Nom"), t("Version"), t("Source"), t("État")]),
                Space::new().height(vis.start as f32 * PAS_LIGNE)
            ];
            for c in &x.cartes[vis.clone()] {
                col = col.push(ligne(
                    app,
                    vec![
                        cellule(nom_paquet(c), None),
                        cellule(c.version.as_str(), Some(d.discret)),
                        cellule(
                            format!("{} · {}", c.backend.nom(), c.source),
                            Some(d.discret),
                        ),
                        cellule(c.etat.nom(), None),
                    ],
                    false,
                ));
            }
            col.push(Space::new().height((x.cartes.len() - vis.end) as f32 * PAS_LIGNE))
                .into()
        }
    };
    page(
        app,
        t("Paquets"),
        t("Tous les paquets, bibliothèques comprises."),
        corps,
    )
}

fn sources(app: &App) -> El<'_> {
    let d = &app.design;
    let corps: El<'_> = match &app.donnees {
        None => squelettes(app, 2),
        Some(x) if x.sources.is_empty() => rien(
            app,
            t("Aucune source"),
            t("Aucun back-end actif ne déclare de source."),
        ),
        Some(x) => {
            let mut col = column![tableau_entete(
                app,
                [t("Nom"), t("Back-end"), t("Confiance"), t("État")]
            )];
            for s in &x.sources {
                let confiance = t(match s.trust {
                    hyprdesk_store::modele::PolitiqueConfiance::Officielle => "officielle",
                    hyprdesk_store::modele::PolitiqueConfiance::Approuvee => "approuvée",
                    hyprdesk_store::modele::PolitiqueConfiance::NonApprouvee => "non approuvée",
                });
                col = col.push(ligne(
                    app,
                    vec![
                        cellule(s.name.as_str(), None),
                        cellule(s.backend.nom(), Some(d.discret)),
                        cellule(confiance, Some(d.discret)),
                        cellule(
                            match (s.enabled, s.synchronise) {
                                (false, _) => t("désactivée").to_string(),
                                (true, Some(quand)) => tf(
                                    "synchronisée {}",
                                    &[&hyprdesk_store::pacman::anciennete(
                                        quand,
                                        hyprdesk_store::maintenant(),
                                    )],
                                ),
                                (true, None) => t("activée").to_string(),
                            },
                            None,
                        ),
                    ],
                    false,
                ));
            }
            col.into()
        }
    };
    page(
        app,
        t("Sources"),
        t("Dépôts et catalogues des back-ends actifs."),
        corps,
    )
}

fn parametres(app: &App) -> El<'_> {
    let d = &app.design;
    let c = &app.config;
    let oui_non = |b: bool| if b { t("oui") } else { t("non") };
    let theme = t(match c.ui.theme {
        hyprdesk_store::config::Theme::System => "système",
        hyprdesk_store::config::Theme::Light => "clair",
        hyprdesk_store::config::Theme::Dark => "sombre",
    });
    let perimetre = t(match c.preferences.default_scope {
        hyprdesk_store::config::PerimetreParDefaut::Ask => "demander",
        hyprdesk_store::config::PerimetreParDefaut::User => "utilisateur",
        hyprdesk_store::config::PerimetreParDefaut::System => "système",
    });
    let lignes: Vec<(&str, String)> = vec![
        (t("Thème"), theme.into()),
        (t("Langue"), c.ui.locale.clone()),
        (
            t("Actualiser le catalogue au lancement"),
            oui_non(c.catalog.refresh_on_launch).into(),
        ),
        (
            t("Fraîcheur du catalogue"),
            tf("{} h", &[&c.catalog.cache_max_age_hours]),
        ),
        (
            t("Cache des images"),
            tf("{} Mio au plus", &[&c.catalog.media_cache_mb]),
        ),
        (
            t("Sources préférées"),
            c.preferences.preferred_sources.join(" → "),
        ),
        (t("Périmètre par défaut"), perimetre.into()),
        (
            t("Constructions communautaires"),
            oui_non(c.security.allow_community_builds).into(),
        ),
        (
            t("Téléchargements non vérifiés"),
            oui_non(c.security.allow_unverified_downloads).into(),
        ),
        (
            t("Installation automatique"),
            oui_non(c.updates.automatic_install).into(),
        ),
        (t("Télémétrie"), t("aucune").into()),
    ];
    let mut col = column![].spacing(2);
    for (k, v) in lignes {
        col = col.push(
            row![
                text(k).size(14).width(Length::FillPortion(3)),
                text(v)
                    .size(14)
                    .color(d.discret)
                    .width(Length::FillPortion(2)),
            ]
            .padding([6, 0]),
        );
    }
    col = col.push(Space::new().height(12)).push(
        text(tf(
            "Réglages lus dans {}",
            &[&app.chemins.fichier_config().display()],
        ))
        .size(13)
        .color(d.discret),
    );
    if let Some(a) = &app.config_avis {
        col = col.push(
            container(text(tf("Configuration ignorée (valeurs par défaut) : {}", &[a])).size(13))
                .padding([8, 12])
                .style(d.avis(d.danger)),
        );
    }
    page(
        app,
        t("Paramètres"),
        t("Préférences de KStore."),
        col.into(),
    )
}

fn diagnostics(app: &App) -> El<'_> {
    let corps: El<'_> = match &app.diagnostic {
        None => rien(
            app,
            t("Diagnostic en cours…"),
            t("Lecture des outils et des caches."),
        ),
        Some(s) => container(text(s.as_str()).size(13).font(Font::MONOSPACE))
            .padding(16)
            .width(Fill)
            .style(app.design.carte())
            .into(),
    };
    page(
        app,
        t("Diagnostics"),
        t("Capacités détectées, versions, caches, erreurs récentes."),
        corps,
    )
}

fn recherche(app: &App) -> El<'_> {
    let q = app.recherche.trim();
    let titre = tf("Résultats pour « {} »", &[&q]);
    let corps: El<'_> = match &app.donnees {
        None => squelettes(app, 6),
        Some(x) => {
            let apps: Vec<&Carte> = x.applications().filter(|c| c.correspond(q)).collect();
            let paquets: Vec<&Carte> = x
                .cartes
                .iter()
                .filter(|c| c.technique && c.correspond(q))
                .collect();
            if apps.is_empty() && paquets.is_empty() {
                let effacer = puce(app, t("Effacer la recherche"), false, Message::Effacer);
                column![
                    rien(
                        app,
                        t("Aucun résultat"),
                        t("Modifiez la recherche ou effacez-la pour tout revoir."),
                    ),
                    container(effacer).center_x(Fill),
                ]
                .into()
            } else {
                let mut col = column![
                    text(format!(
                        "{}, {}",
                        nombre(apps.len(), t("{} application"), t("{} applications")),
                        nombre(paquets.len(), t("{} autre paquet"), t("{} autres paquets"))
                    ))
                    .size(13)
                    .color(app.design.discret)
                ]
                .spacing(14);
                if !apps.is_empty() {
                    col = col.push(grille_cartes(app, apps, ENTETE));
                }
                if !paquets.is_empty() {
                    col = col.push(text(t("Paquets")).size(16).font(gras()));
                    // Le tableau dans sa propre colonne : lignes serrées.
                    let mut tab = column![tableau_entete(
                        app,
                        [t("Nom"), t("Version"), t("Source"), t("État")]
                    )];
                    let reste = paquets.len().saturating_sub(MAX_LIGNES);
                    for c in paquets.into_iter().take(MAX_LIGNES) {
                        tab = tab.push(ligne(
                            app,
                            vec![
                                cellule(nom_paquet(c), None),
                                cellule(c.version.as_str(), Some(app.design.discret)),
                                cellule(
                                    format!("{} · {}", c.backend.nom(), c.source),
                                    Some(app.design.discret),
                                ),
                                cellule(c.etat.nom(), None),
                            ],
                            false,
                        ));
                    }
                    col = col.push(tab);
                    if reste > 0 {
                        col = col.push(
                            text(nombre(
                                reste,
                                t("… et {} autre : précisez la recherche"),
                                t("… et {} autres : précisez la recherche"),
                            ))
                            .size(13)
                            .color(app.design.discret),
                        );
                    }
                }
                col.into()
            }
        }
    };
    let mut col = column![text(titre).size(28).font(gras()),].spacing(18);
    if let Some(a) = avis(app) {
        col = col.push(a);
    }
    col.push(corps).into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resume_tronque() {
        assert_eq!(resume("court", 300.0), "court");
        let long = "x".repeat(500);
        let r = resume(&long, 300.0);
        assert!(r.ends_with('…') && r.chars().count() < 100);
    }

    #[test]
    fn categories_traduites() {
        assert_eq!(categorie("Development"), "Développement");
        assert_eq!(categorie("Inconnue"), "Inconnue");
    }
}
