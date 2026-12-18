//! Vue de l'explorateur (MLG-720) : l'arbre sous la racine, ses menus et
//! ses saisies, dans le volet de gauche ; sa navigation (MLG-723) et sa
//! recherche, celle de HyprFiles (MLG-724).

use std::path::Path;

use iced::widget::{
    Space, button, column, container, image, mouse_area, row, scrollable, svg, text, text_input,
    tooltip,
};
use iced::{Alignment, Background, Border, Color, Element, Fill, Font, Padding, font, mouse};

use super::{MINDLOG, petit};
use crate::app::{App, CHAMP_FICHIER, CHAMP_RECHERCHE, Geste, Icone, Message};
use crate::explorateur::{Edition, Entree, Ligne};
use crate::langue::{t, tf};

const RETRAIT: f32 = 14.0;
const ICONE: f32 = 16.0;

fn geste(g: Geste) -> Message {
    Message::Fichiers(g)
}

/// Bouton de navigation : un signe, son nom en bulle.
fn nav<'a>(
    app: &'a App,
    signe: &'a str,
    aide: &'static str,
    m: Option<Message>,
) -> Element<'a, Message> {
    let d = &app.design;
    let b = button(text(signe).size(14).wrapping(text::Wrapping::None))
        .padding([2, 7])
        .style(d.element(false))
        .on_press_maybe(m);
    tooltip(
        b,
        container(text(aide).size(12))
            .padding([3, 7])
            .style(d.carte()),
        tooltip::Position::Bottom,
    )
    .gap(4)
    .into()
}

/// Précédent, suivant, dossier parent, dossier personnel, relire.
fn navigation<'a>(app: &'a App, racine: &Path) -> Element<'a, Message> {
    let f = &app.fichiers;
    let maison = std::env::var_os("HOME").map(std::path::PathBuf::from);
    let chez_soi = maison.as_deref() == Some(racine);
    row![
        nav(
            app,
            "←",
            t("Précédent (alt+←)"),
            (!f.arriere.is_empty()).then(|| geste(Geste::Precedent))
        ),
        nav(
            app,
            "→",
            t("Suivant (alt+→)"),
            (!f.avant.is_empty()).then(|| geste(Geste::Suivant))
        ),
        nav(
            app,
            "↑",
            t("Dossier parent (alt+↑)"),
            racine.parent().map(|_| geste(Geste::Monter))
        ),
        nav(
            app,
            "⌂",
            t("Dossier personnel (alt+origine)"),
            (maison.is_some() && !chez_soi).then(|| geste(Geste::Accueil))
        ),
        nav(app, "⟳", t("Relire (F5)"), Some(geste(Geste::Actualiser))),
    ]
    .spacing(2)
    .into()
}

pub fn fichiers(app: &App) -> Element<'_, Message> {
    let d = &app.design;
    let racine = app.racine_fichiers();
    let nom = racine
        .file_name()
        .map_or_else(|| racine.to_string_lossy(), |n| n.to_string_lossy())
        .into_owned();
    let tete = column![
        navigation(app, &racine),
        text(nom)
            .size(14)
            .font(Font {
                weight: font::Weight::Bold,
                ..MINDLOG
            })
            .wrapping(text::Wrapping::None)
            .width(Fill),
    ]
    .spacing(6);
    let mut lignes: Vec<Element<'_, Message>> = Vec::new();
    let arbre = &app.fichiers.arbre;
    for l in arbre.lignes(&racine) {
        match l {
            Ligne::Entree(prof, e) => {
                let renomme = matches!(&arbre.edition,
                    Some(Edition::Renommer { chemin, .. }) if *chemin == e.chemin);
                if renomme {
                    lignes.push(saisie(app, prof, e.dossier));
                } else {
                    lignes.push(ligne(app, prof, e));
                }
                if arbre.menu.as_ref() == Some(&e.chemin) {
                    lignes.push(menu(app, prof, e));
                }
            }
            Ligne::Nouveau(prof) => {
                let dossier = matches!(&arbre.edition, Some(Edition::Creer { dossier: true, .. }));
                lignes.push(saisie(app, prof, dossier));
            }
            Ligne::Reste(prof, n) => lignes.push(note(app, prof, tf("… et {} autres", &[&n]))),
            Ligne::Erreur(prof, e) => lignes.push(note(app, prof, e.to_owned())),
        }
    }
    let liste: Element<'_, Message> = if lignes.is_empty() {
        container(text(t("Dossier vide")).size(13).color(d.discret))
            .padding(8)
            .height(Fill)
            .into()
    } else {
        scrollable(column(lignes).spacing(1).padding(Padding::ZERO.right(8)))
            .height(Fill)
            .into()
    };
    let suit = app.config.racine_fichiers.is_none();
    let pied = row![
        petit(
            d,
            t("+ Fichier"),
            false,
            Some(geste(Geste::Nouveau {
                dans: racine.clone(),
                dossier: false
            }))
        ),
        petit(
            d,
            t("+ Dossier"),
            false,
            Some(geste(Geste::Nouveau {
                dans: racine.clone(),
                dossier: true
            }))
        ),
        petit(
            d,
            t("Cachés"),
            app.config.caches,
            Some(geste(Geste::Caches))
        ),
        petit(d, t("Suivre"), suit, Some(geste(Geste::Suivre))),
    ]
    .spacing(2)
    .wrap();
    column![tete, liste, pied].spacing(8).into()
}

fn icone(i: Option<&Icone>) -> Element<'_, Message> {
    match i {
        Some(Icone::Svg(h)) => svg(h.clone()).width(ICONE).height(ICONE).into(),
        Some(Icone::Image(h)) => image(h.clone()).width(ICONE).height(ICONE).into(),
        None => Space::new().width(ICONE).height(ICONE).into(),
    }
}

fn ligne<'a>(app: &'a App, prof: usize, e: &'a Entree) -> Element<'a, Message> {
    let d = &app.design;
    let fl = if !e.dossier {
        " "
    } else if app.fichiers.arbre.ouverts.contains(&e.chemin) {
        "▾"
    } else {
        "▸"
    };
    let courant = app.note.chemin.as_deref() == Some(e.chemin.as_path());
    let survol = app.fichiers.survol.as_deref() == Some(e.chemin.as_path())
        || app.fichiers.arbre.menu.as_deref() == Some(e.chemin.as_path());
    let (accent, releve) = (d.accent, d.releve);
    let contenu = row![
        Space::new().width(RETRAIT * prof as f32),
        text(fl).size(11).width(10).color(d.discret),
        icone(app.fichiers.icone(&e.chemin)),
        text(e.nom.as_str()).size(13).wrapping(text::Wrapping::None),
    ]
    .spacing(5)
    .align_y(Alignment::Center);
    let boite = container(contenu)
        .width(Fill)
        .padding([3, 6])
        .clip(true)
        .style(move |_| container::Style {
            background: if courant {
                Some(Background::Color(Color { a: 0.22, ..accent }))
            } else if survol {
                Some(Background::Color(releve))
            } else {
                None
            },
            border: Border {
                radius: 6.0.into(),
                ..Default::default()
            },
            ..Default::default()
        });
    let p = e.chemin.clone();
    mouse_area(boite)
        .interaction(mouse::Interaction::Pointer)
        .on_press(geste(Geste::Appui(p.clone())))
        .on_release(geste(Geste::Relache(p.clone())))
        .on_right_press(geste(Geste::Menu(Some(p.clone()))))
        .on_move({
            let p = p.clone();
            move |pt| geste(Geste::Bouge(p.clone(), pt))
        })
        .on_enter(geste(Geste::Survol(Some(p))))
        .on_exit(geste(Geste::Survol(None)))
        .into()
}

fn saisie(app: &App, prof: usize, dossier: bool) -> Element<'_, Message> {
    let d = &app.design;
    let nom = app.fichiers.arbre.edition.as_ref().map_or("", Edition::nom);
    let indice = if dossier {
        t("Nom du dossier")
    } else {
        t("Nom du fichier")
    };
    row![
        Space::new().width(RETRAIT * prof as f32 + 15.0),
        text_input(indice, nom)
            .id(CHAMP_FICHIER)
            .on_input(|s| geste(Geste::Saisie(s)))
            .on_submit(geste(Geste::Valider))
            .size(13)
            .padding([3, 6])
            .style(d.champ()),
    ]
    .align_y(Alignment::Center)
    .into()
}

fn note(app: &App, prof: usize, s: String) -> Element<'_, Message> {
    row![
        Space::new().width(RETRAIT * prof as f32 + 15.0),
        text(s).size(12).color(app.design.discret),
    ]
    .padding([2, 6])
    .into()
}

/// Menu d'un élément, sous sa ligne.
fn menu<'a>(app: &'a App, prof: usize, e: &'a Entree) -> Element<'a, Message> {
    let d = &app.design;
    let p = e.chemin.clone();
    let dans = if e.dossier {
        p.clone()
    } else {
        p.parent().map_or_else(|| p.clone(), Path::to_path_buf)
    };
    let choix = |nom: &'a str, g: Geste| -> Element<'a, Message> {
        button(text(nom).size(13).wrapping(text::Wrapping::None))
            .width(Fill)
            .padding([3, 8])
            .style(d.element(false))
            .on_press(geste(g))
            .into()
    };
    let mut c = column![
        choix(
            t("Nouveau fichier"),
            Geste::Nouveau {
                dans: dans.clone(),
                dossier: false
            }
        ),
        choix(
            t("Nouveau dossier"),
            Geste::Nouveau {
                dans,
                dossier: true
            }
        ),
        choix(t("Renommer"), Geste::Renommer(p.clone())),
    ];
    if e.dossier {
        c = c.push(choix(t("Prendre comme racine"), Geste::Racine(p.clone())));
    }
    c = c.push(choix(t("Copier le chemin"), Geste::CopierChemin(p.clone())));
    let montrer = if app.fichiers.hyprfiles {
        t("Montrer dans HyprFiles")
    } else {
        t("Montrer dans les fichiers")
    };
    c = c.push(choix(montrer, Geste::Montrer(p.clone())));
    c = c.push(choix(t("Mettre à la corbeille"), Geste::Corbeille(p)));
    row![
        Space::new().width(RETRAIT * prof as f32 + 15.0),
        container(c.spacing(1))
            .padding(4)
            .width(Fill)
            .style(d.carte()),
    ]
    .into()
}

// ---- Recherche (MLG-724) ----

/// La recherche de HyprFiles sous la racine de l'explorateur : son champ,
/// ses résultats (fichiers, et lignes pour `content:`), son bilan.
pub fn recherche(app: &App) -> Element<'_, Message> {
    let d = &app.design;
    let r = &app.fichiers.recherche;
    let racine = r.racine.clone().unwrap_or_else(|| app.racine_fichiers());
    let champ = text_input(t("Chercher (nom, ext:md, content:…)"), &r.requete)
        .id(CHAMP_RECHERCHE)
        .on_input(|q| geste(Geste::Requete(q)))
        .on_submit(geste(Geste::Lancer(0)))
        .size(13)
        .padding([5, 8])
        .style(d.champ());
    let lieu = text(tf(
        "Dans {}",
        &[&racine
            .file_name()
            .map_or_else(|| racine.to_string_lossy(), |n| n.to_string_lossy())],
    ))
    .size(12)
    .color(d.discret)
    .wrapping(text::Wrapping::None);
    let mut lignes: Vec<Element<'_, Message>> = Vec::new();
    for tr in &r.trouves {
        let rel = tr.chemin.strip_prefix(&racine).unwrap_or(&tr.chemin);
        let nom = tr
            .chemin
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let dossier = rel
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .map(|p| p.display().to_string());
        let mut c = column![
            row![
                icone(app.fichiers.icone(&tr.chemin)),
                text(nom).size(13).wrapping(text::Wrapping::None),
            ]
            .spacing(5)
            .align_y(Alignment::Center)
        ];
        if let Some(p) = dossier {
            c = c.push(
                text(p)
                    .size(11)
                    .color(d.discret)
                    .wrapping(text::Wrapping::None),
            );
        }
        lignes.push(resultat(app, c.into(), tr.chemin.clone(), None, 0.0));
        for (l, col, extrait) in &tr.lignes {
            let e = row![
                text(format!("{}", l + 1))
                    .size(11)
                    .color(d.discret)
                    .width(34),
                text(extrait.as_str())
                    .size(12)
                    .font(iced::Font::MONOSPACE)
                    .wrapping(text::Wrapping::None),
            ]
            .spacing(4);
            lignes.push(resultat(
                app,
                e.into(),
                tr.chemin.clone(),
                Some((*l, *col)),
                RETRAIT,
            ));
        }
    }
    let bilan = match &r.bilan {
        _ if r.requete.trim().is_empty() => String::from(t(
            "Mots du nom, ou ext:, type:, path:, content:, size:>1mb, modified:today ; OR, NOT, guillemets.",
        )),
        None => tf("Recherche… {} trouvés", &[&r.trouves.len()]),
        Some(b) if b.erreur.is_some() => b.erreur.clone().unwrap_or_default(),
        Some(b) if b.coupee => tf("{} trouvés (recherche limitée)", &[&r.trouves.len()]),
        Some(_) if r.trouves.is_empty() => t("Rien trouvé").to_owned(),
        Some(_) => tf("{} trouvés", &[&r.trouves.len()]),
    };
    let liste: Element<'_, Message> =
        scrollable(column(lignes).spacing(1).padding(Padding::ZERO.right(8)))
            .height(Fill)
            .into();
    let pied = row![petit(
        d,
        t("Cachés"),
        app.config.caches,
        Some(geste(Geste::Caches))
    ),]
    .spacing(2);
    column![
        champ,
        lieu,
        text(bilan).size(12).color(d.discret),
        liste,
        pied
    ]
    .spacing(6)
    .into()
}

/// Une ligne de résultat cliquable : ouvre le fichier (à la ligne donnée),
/// ou place l'explorateur dans le dossier.
fn resultat<'a>(
    app: &'a App,
    contenu: Element<'a, Message>,
    chemin: std::path::PathBuf,
    ou: Option<(usize, usize)>,
    retrait: f32,
) -> Element<'a, Message> {
    let d = &app.design;
    button(row![Space::new().width(retrait), contenu])
        .width(Fill)
        .padding([3, 6])
        .style(d.element(false))
        .on_press(geste(Geste::Resultat(chemin, ou)))
        .into()
}
