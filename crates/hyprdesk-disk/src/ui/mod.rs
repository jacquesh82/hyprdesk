//! Vues de HyprDisk : les lieux à gauche ; à droite le dossier montré, ses
//! types de fichiers, son graphique et ses listes.

pub mod style;

use std::path::{Path, PathBuf};

use hyprdesk_disk::analyse::{CATEGORIES, Mesure};
use hyprdesk_disk::couleurs;
use hyprdesk_disk::graphe::{self, Forme, Graphe};
use hyprdesk_disk::lieux::Lieu;
use hyprdesk_i18n::tr;
use hyprdesk_preview::dirstats::{files_label, percent, short_size};
use iced::widget::text::Wrapping;
use iced::widget::{
    Space, button, column, container, responsive, row, scrollable, stack, text, text_input,
};
use iced::{Alignment, Border, Color, Element, Fill, Font, Length, font};

use crate::app::{App, CHAMP, Cible, Message, Onglet, Parcours, Vue};
use crate::etat::tilde;
use crate::rapport;
use style::Design;

type El<'a> = Element<'a, Message>;

const NOM: &str = "HyprDisk";
/// Sous cette largeur, les lieux passent en une ligne au-dessus.
const LARGE: f32 = 900.0;
/// Sous cette largeur de page, le graphique passe au-dessus des listes.
const DEUX_COLONNES: f32 = 780.0;
const LIEUX: f32 = 220.0;
const MARGE: f32 = 14.0;

const GRAS: Font = Font {
    weight: font::Weight::Semibold,
    ..Font::with_name("Mindlog")
};

pub fn vue(app: &App) -> El<'_> {
    let fond = app.design.fond;
    let page = responsive(move |t| {
        if t.width >= LARGE {
            row![lieux(app), page(app, t.width - LIEUX - MARGE)]
                .spacing(MARGE)
                .into()
        } else {
            column![lieux_en_ligne(app), page(app, t.width)]
                .spacing(MARGE)
                .into()
        }
    });
    // Par-dessus la page : rien ne bouge sous le pointeur quand un message
    // arrive.
    container(stack![page].push(bulle(app).map(|b| container(b).center_x(Fill).align_bottom(Fill))))
        .padding(MARGE)
        .style(move |_| container::Style {
            background: Some(fond.into()),
            ..Default::default()
        })
        .into()
}

// --- Pièces ----------------------------------------------------------------

fn petit<'a>(s: impl text::IntoFragment<'a>, c: Color) -> text::Text<'a> {
    text(s).size(12).color(c)
}

fn titre<'a>(d: &Design, s: &'a str) -> El<'a> {
    text(s).size(14).font(GRAS).color(d.accent).into()
}

fn geste<'a>(d: &Design, s: &'a str, m: Option<Message>) -> El<'a> {
    button(text(s).size(12).wrapping(Wrapping::None))
        .padding([5, 10])
        .style(d.geste())
        .on_press_maybe(m)
        .into()
}

/// Un choix parmi quelques-uns, côte à côte.
fn choix<'a, const N: usize>(d: &Design, v: [(&'a str, bool, Message); N]) -> El<'a> {
    row(v.map(|(s, choisi, m)| {
        button(text(s).size(12).wrapping(Wrapping::None))
            .padding([5, 10])
            .style(d.element(choisi))
            .on_press(m)
            .into()
    }))
    .spacing(2)
    .into()
}

fn bloc<'a>(c: Color, rayon: f32) -> container::Container<'a, Message> {
    container(Space::new()).style(move |_| container::Style {
        background: Some(c.into()),
        border: Border::default().rounded(rayon),
        ..Default::default()
    })
}

fn pastille<'a>(c: Color) -> El<'a> {
    bloc(c, 3.0).width(10).height(10).into()
}

/// Une barre remplie à `part` (0 à 1).
fn jauge<'a>(d: &Design, part: f32, c: Color, haut: f32) -> El<'a> {
    let plein = ((part.clamp(0.0, 1.0) * 1000.0) as u16).max(u16::from(part > 0.0) * 6);
    let mut r = row![].width(Fill).height(haut);
    if plein > 0 {
        r = r.push(
            bloc(c, haut / 2.0)
                .width(Length::FillPortion(plein))
                .height(haut),
        );
    }
    if plein < 1000 {
        r = r.push(Space::new().width(Length::FillPortion(1000 - plein)));
    }
    let piste = d.trait_;
    container(r)
        .style(move |_| container::Style {
            background: Some(piste.into()),
            border: Border::default().rounded(haut / 2.0),
            ..Default::default()
        })
        .into()
}

fn part(a: u64, total: u64) -> f32 {
    if total == 0 {
        0.0
    } else {
        a as f32 / total as f32
    }
}

// --- Lieux -----------------------------------------------------------------

fn lieux(app: &App) -> El<'_> {
    let d = &app.design;
    let courant = app.lieu_courant();
    let liste = column(
        app.lieux
            .iter()
            .map(|l| lieu(d, l, courant == Some(&*l.chemin))),
    )
    .spacing(4);
    container(
        column![
            container(text(NOM).size(18).font(GRAS)).padding([4, 10]),
            scrollable(liste).height(Fill),
            geste(d, tr("Choisir un dossier…"), Some(Message::Choisir)),
            partitions(app),
        ]
        .spacing(10),
    )
    .padding(10)
    .width(LIEUX)
    .height(Fill)
    .style(d.carte())
    .into()
}

fn lieu<'a>(d: &Design, l: &'a Lieu, choisi: bool) -> El<'a> {
    let mut c = column![
        text(l.nom.as_str())
            .size(14)
            .wrapping(Wrapping::WordOrGlyph)
    ]
    .spacing(5);
    if let Some(e) = l.espace {
        c = c.push(jauge(d, e.part(), d.niveau(e.part()), 5.0));
        c = c.push(petit(
            tr!(
                "{libre} libres sur {total}",
                libre = short_size(e.libre),
                total = short_size(e.total)
            ),
            d.discret,
        ));
    }
    button(c.width(Fill))
        .padding(10)
        .width(Fill)
        .style(d.element(choisi))
        .on_press(Message::Analyser(l.chemin.clone()))
        .into()
}

/// L'entrée du panneau des partitions.
fn partitions(app: &App) -> El<'_> {
    button(
        text(tr("Partitions et formatage…"))
            .size(12)
            .wrapping(Wrapping::None),
    )
    .padding([5, 10])
    .style(app.design.element(app.partitions.is_some()))
    .on_press(Message::Partitions)
    .into()
}

fn lieux_en_ligne(app: &App) -> El<'_> {
    let d = &app.design;
    let courant = app.lieu_courant();
    row(app.lieux.iter().map(|l| {
        button(text(l.nom.as_str()).size(12))
            .padding([5, 10])
            .style(d.element(courant == Some(&*l.chemin)))
            .on_press(Message::Analyser(l.chemin.clone()))
            .into()
    }))
    .push(geste(d, tr("Choisir un dossier…"), Some(Message::Choisir)))
    .push(partitions(app))
    .spacing(6)
    .wrap()
    .into()
}

// --- Page ------------------------------------------------------------------

fn page(app: &App, largeur: f32) -> El<'_> {
    let d = &app.design;
    if let Some(p) = &app.partitions {
        let entete = row![
            text(tr("Partitions et formatage"))
                .size(18)
                .font(GRAS)
                .width(Fill),
            geste(
                d,
                tr("Retour à l'analyse"),
                (!p.occupe()).then_some(Message::Partitions)
            ),
        ]
        .align_y(Alignment::Center);
        let corps = container(p.vue(d.partitions()).map(Message::Panneau))
            .padding(16)
            .width(Fill)
            .style(d.carte());
        return column![
            entete,
            scrollable(container(corps).padding(iced::Padding::ZERO.right(12))).height(Fill)
        ]
        .spacing(12)
        .width(Fill)
        .into();
    }
    let mut tete = column![
        row![
            text_input(tr("Dossier à analyser"), &app.saisie)
                .id(CHAMP)
                .on_input(Message::Saisie)
                .on_submit(Message::Valider)
                .size(14)
                .padding([7, 12])
                .style(d.champ()),
            button(text(tr("Analyser")).size(13))
                .padding([7, 14])
                .style(d.plein(d.accent))
                .on_press(Message::Valider),
        ]
        .spacing(8)
        .align_y(Alignment::Center),
    ]
    .spacing(12);
    let Some(v) = &app.vue else {
        let corps: El<'_> = match &app.parcours {
            Some(p) => premier_parcours(app, p),
            None => text(tr("Choisissez un lieu ou un dossier à analyser."))
                .size(14)
                .color(d.discret)
                .into(),
        };
        return tete.push(container(corps).center(Fill)).width(Fill).into();
    };
    tete = tete.push(entete(app, v)).push(types(app, v));
    if largeur >= DEUX_COLONNES {
        tete.push(
            row![
                container(dessin(app, v, Fill)).width(Length::FillPortion(11)),
                container(listes(app, v, Fill)).width(Length::FillPortion(14)),
            ]
            .spacing(MARGE)
            .height(Fill),
        )
        .width(Fill)
        .into()
    } else {
        let corps = column![
            dessin(app, v, Length::Fixed(340.0)),
            listes(app, v, Length::Shrink)
        ]
        .spacing(MARGE);
        scrollable(container(tete.push(corps)).padding(iced::Padding::ZERO.right(12)))
            .height(Fill)
            .width(Fill)
            .into()
    }
}

/// Ce qui est compté jusqu'ici, situé dans le volume quand c'en est un.
fn compte(p: &Parcours) -> String {
    let (n, t) = (
        files_label(p.suivi.fichiers()),
        short_size(p.suivi.disque()),
    );
    match p.attendu {
        Some(a) => tr!(
            "{files} · {size} sur {total}",
            files = n,
            size = t,
            total = short_size(a)
        ),
        None => tr!("{files} · {size}", files = n, size = t),
    }
}

fn premier_parcours<'a>(app: &'a App, p: &Parcours) -> El<'a> {
    let d = &app.design;
    let ou = graphe::abrégé(&tilde(&p.suivi.courant(), &app.maison), 420.0, 12.0);
    let mut c = column![
        text(tr!("Lecture de {p}…", p = tilde(&p.racine, &app.maison)))
            .size(18)
            .font(GRAS),
        text(compte(p)).size(14),
    ]
    .spacing(12)
    .align_x(Alignment::Center);
    if let Some(a) = p.attendu {
        c = c.push(container(jauge(d, part(p.suivi.disque(), a), d.accent, 6.0)).width(320));
    }
    c.push(petit(ou, d.discret).wrapping(Wrapping::None))
        .push(geste(d, tr("Arrêter"), Some(Message::Arreter)))
        .into()
}

/// En bas de la fenêtre : la relecture en cours, sinon le dernier message.
fn bulle(app: &App) -> Option<El<'_>> {
    let d = &app.design;
    let (texte, couleur, bouton) = match (&app.parcours, &app.note) {
        (Some(p), _) if app.vue.is_some() => (
            format!(
                "{}  {}",
                tr!("Lecture de {p}…", p = tilde(&p.racine, &app.maison)),
                compte(p)
            ),
            d.encre,
            geste(d, tr("Arrêter"), Some(Message::Arreter)),
        ),
        (_, Some(n)) => {
            let (s, c) = match n {
                Ok(s) => (s, d.succes),
                Err(s) => (s, d.danger),
            };
            (
                s.clone(),
                c,
                geste(d, tr("Fermer"), Some(Message::FermerNote)),
            )
        }
        _ => return None,
    };
    let (fond, trait_) = (d.releve, couleur);
    Some(
        container(
            row![text(texte).size(13).color(couleur), bouton]
                .spacing(14)
                .align_y(Alignment::Center),
        )
        .padding([8, 14])
        .style(move |_| container::Style {
            background: Some(fond.into()),
            border: Border {
                color: Color { a: 0.4, ..trait_ },
                width: 1.0,
                radius: 12.0.into(),
            },
            ..Default::default()
        })
        .into(),
    )
}

/// Le fil d'Ariane de `p` : (nom montré, chemin), depuis le dossier
/// personnel s'il est dessous, depuis `/` ailleurs.
fn ariane(p: &Path, maison: &Path) -> Vec<(String, PathBuf)> {
    let (mut acc, base, reste) = match p.strip_prefix(maison) {
        Ok(r) if maison != Path::new("/") => {
            (maison.to_path_buf(), tr("Dossier personnel").to_string(), r)
        }
        _ => (
            PathBuf::from("/"),
            "/".to_string(),
            p.strip_prefix("/").unwrap_or(p),
        ),
    };
    let mut v = vec![(base, acc.clone())];
    for c in reste.components() {
        acc.push(c);
        v.push((c.as_os_str().to_string_lossy().into_owned(), acc.clone()));
    }
    v
}

fn entete<'a>(app: &'a App, v: &'a Vue) -> El<'a> {
    let d = &app.design;
    let etapes = ariane(&v.chemin, &app.maison);
    let dernier = etapes.len() - 1;
    let mut fil = row![].spacing(2).align_y(Alignment::Center);
    for (i, (nom, chemin)) in etapes.into_iter().enumerate() {
        if i > 0 {
            fil = fil.push(text("›").size(14).color(d.discret));
        }
        let t = text(nom).size(14);
        fil = fil.push(if i == dernier {
            El::from(container(t.font(GRAS)).padding([3, 6]))
        } else {
            button(t.color(d.accent))
                .padding([3, 6])
                .style(d.element(false))
                .on_press(Message::Analyser(chemin))
                .into()
        });
    }
    let total = app
        .analyse
        .as_ref()
        .map(|a| rapport::total(a, v.id, app.mesure))
        .unwrap_or_default();
    column![
        row![
            container(fil.wrap()).width(Fill),
            geste(d, tr("Ouvrir"), Some(Message::Ouvrir(v.chemin.clone()))),
            geste(
                d,
                tr("Rafraîchir"),
                app.parcours.is_none().then_some(Message::Rafraichir)
            ),
        ]
        .spacing(6)
        .align_y(Alignment::Center),
        row![
            text(total).size(18).font(GRAS).width(Fill),
            choix(
                d,
                [
                    (
                        tr("Place sur le disque"),
                        app.mesure == Mesure::Disque,
                        Message::Mesure(Mesure::Disque)
                    ),
                    (
                        tr("Taille des fichiers"),
                        app.mesure == Mesure::Apparente,
                        Message::Mesure(Mesure::Apparente)
                    ),
                ]
            ),
        ]
        .align_y(Alignment::Center),
    ]
    .spacing(8)
    .into()
}

/// La barre des types et sa légende ; un type cliqué filtre les fichiers.
fn types<'a>(app: &'a App, v: &'a Vue) -> El<'a> {
    let d = &app.design;
    let m = app.mesure;
    let total = v.total.taille(m);
    let presents = || {
        v.types
            .iter()
            .enumerate()
            .filter(move |(_, p)| p.taille(m) > 0)
    };
    let barre = row(presents().map(|(i, p)| {
        let l = ((part(p.taille(m), total) * 1000.0) as u16).max(4);
        bloc(d.types[i], 2.0)
            .width(Length::FillPortion(l))
            .height(12)
            .into()
    }))
    .spacing(2);
    let legende = row(presents().map(|(i, p)| {
        button(
            row![
                pastille(d.types[i]),
                text(tr(CATEGORIES[i].label())).size(13),
                text(short_size(p.taille(m))).size(13).font(GRAS),
                petit(percent(p.taille(m), total), d.discret),
            ]
            .spacing(7)
            .align_y(Alignment::Center),
        )
        .padding([4, 8])
        .style(d.element(app.genre == Some(i as u8)))
        .on_press(Message::Genre(i as u8))
        .into()
    }))
    .spacing(4)
    .wrap();
    column![barre, legende].spacing(6).into()
}

fn dessin<'a>(app: &'a App, v: &'a Vue, h: Length) -> El<'a> {
    let d = &app.design;
    let corps: El<'a> = if v.arbre.enfants.is_empty() {
        container(
            text(tr("Aucun sous-dossier assez gros pour être dessiné."))
                .size(13)
                .color(d.discret),
        )
        .center_x(Fill)
        .center_y(h)
        .into()
    } else {
        graphe::vue(
            Graphe {
                arbre: v.arbre.clone(),
                forme: app.forme,
                accent: d.accent,
                bg: d.surface,
                fg: d.encre,
                dim: d.discret,
                font: Font::with_name("Mindlog"),
                ouvrir: Box::new(Message::Suivre),
            },
            h,
        )
    };
    container(
        column![
            row![
                container(titre(d, tr("Par dossier"))).width(Fill),
                choix(
                    d,
                    [
                        (
                            tr("Anneaux"),
                            app.forme == Forme::Anneaux,
                            Message::Forme(Forme::Anneaux)
                        ),
                        (
                            tr("Carte"),
                            app.forme == Forme::Carte,
                            Message::Forme(Forme::Carte)
                        ),
                    ]
                ),
            ]
            .align_y(Alignment::Center),
            corps,
            petit(
                tr("Survolez pour lire un dossier, cliquez pour y entrer."),
                d.discret
            ),
        ]
        .spacing(10),
    )
    .padding(MARGE)
    .style(d.carte())
    .into()
}

fn listes<'a>(app: &'a App, v: &'a Vue, hauteur: Length) -> El<'a> {
    let d = &app.design;
    let mut entete = row![choix(
        d,
        [
            (
                tr("Dossiers"),
                app.onglet == Onglet::Dossiers,
                Message::Onglet(Onglet::Dossiers)
            ),
            (
                tr("Plus gros fichiers"),
                app.onglet == Onglet::Fichiers,
                Message::Onglet(Onglet::Fichiers)
            ),
        ]
    )]
    .spacing(8)
    .align_y(Alignment::Center);
    if let Some(g) = app.genre.filter(|_| app.onglet == Onglet::Fichiers) {
        entete = entete.push(Space::new().width(Fill)).push(
            button(
                row![
                    pastille(d.types[g as usize]),
                    text(tr(CATEGORIES[g as usize].label())).size(12),
                    text("×").size(14),
                ]
                .spacing(6)
                .align_y(Alignment::Center),
            )
            .padding([4, 8])
            .style(d.geste())
            .on_press(Message::Genre(g)),
        );
    }
    let lignes = match app.onglet {
        Onglet::Dossiers => dossiers(app, v),
        Onglet::Fichiers => fichiers(app, v),
    };
    let lignes: El<'a> = if hauteur == Length::Shrink {
        lignes
    } else {
        scrollable(container(lignes).padding(iced::Padding::ZERO.right(14)))
            .height(hauteur)
            .into()
    };
    container(column![entete, lignes].spacing(10))
        .padding(MARGE)
        .width(Fill)
        .height(hauteur)
        .style(d.carte())
        .into()
}

/// Une ligne : couleur, nom (et ce qui le précise), taille, part, gestes.
/// Quand elle attend sa confirmation, la question prend la place des gestes.
fn ligne<'a>(
    app: &'a App,
    couleur: Color,
    nom: El<'a>,
    taille: u64,
    ouvrir: (&'a str, PathBuf),
    cible: Cible,
    jetable: bool,
) -> El<'a> {
    let d = &app.design;
    let total = app.vue.as_ref().map_or(0, |v| v.total.taille(app.mesure));
    let gestes: El<'a> = if app.confirmer.as_ref() == Some(&cible) {
        row![
            button(text(tr("Mettre à la corbeille")).size(12))
                .padding([5, 10])
                .style(d.plein(d.danger))
                .on_press(Message::Confirmer),
            geste(d, tr("Annuler"), Some(Message::Annuler)),
        ]
        .spacing(6)
        .into()
    } else if app.en_cours.as_ref() == Some(&cible) {
        petit(tr("Mise à la corbeille…"), d.discret).into()
    } else {
        let mut r = row![geste(d, ouvrir.0, Some(Message::Ouvrir(ouvrir.1)))].spacing(6);
        if jetable {
            let libre = app.en_cours.is_none();
            r = r.push(geste(
                d,
                tr("Corbeille…"),
                libre.then_some(Message::Demander(cible)),
            ));
        }
        r.into()
    };
    let p = part(taille, total);
    column![
        row![
            pastille(couleur),
            container(nom).width(Fill).clip(true),
            text(short_size(taille)).size(13).font(GRAS),
            petit(percent(taille, total), d.discret)
                .width(40)
                .align_x(Alignment::End),
            gestes,
        ]
        .spacing(8)
        .align_y(Alignment::Center),
        jauge(d, p, couleur, 4.0),
    ]
    .spacing(5)
    .into()
}

fn dossiers<'a>(app: &'a App, v: &'a Vue) -> El<'a> {
    let d = &app.design;
    let neutre = Color { a: 0.35, ..d.encre };
    let mut c = column(v.dossiers.iter().enumerate().map(|(i, l)| {
        // Les dossiers du graphique sont les premiers de la liste, dans le
        // même ordre : même rang, même couleur.
        let couleur = if i < v.arbre.enfants.len() {
            couleurs::branche(i, 1, d.accent, d.surface)
        } else {
            neutre
        };
        let nom = button(text(l.nom.as_str()).size(13).wrapping(Wrapping::None))
            .padding([3, 6])
            .style(d.element(false))
            .on_press(Message::Entrer(l.id));
        ligne(
            app,
            couleur,
            nom.into(),
            l.taille,
            (tr("Ouvrir"), l.chemin.clone()),
            Cible {
                chemin: l.chemin.clone(),
                dossier: true,
            },
            l.jetable,
        )
    }))
    .spacing(10);
    let Some(a) = &app.analyse else {
        return c.into();
    };
    let mut notes = Vec::new();
    if v.autres.0 > 0 {
        notes.push(tr!(
            "{n} autres dossiers : {size}",
            n = v.autres.0,
            size = short_size(v.autres.1)
        ));
    }
    let propre = a.dossier(v.id).propre.taille(app.mesure);
    if propre > 0 {
        notes.push(tr!(
            "Fichiers de ce dossier : {size}",
            size = short_size(propre)
        ));
    }
    if v.dossiers.is_empty() {
        c = c.push(text(tr("Aucun sous-dossier.")).size(13).color(d.discret));
        // Au bout de l'arbre, ce sont les fichiers qui pèsent.
        if !v.fichiers.is_empty() {
            c = c.push(fichiers(app, v));
        }
    }
    notes.extend(rapport::notes(a));
    c.extend(notes.into_iter().map(|n| petit(n, d.discret).into()))
        .into()
}

fn fichiers<'a>(app: &'a App, v: &'a Vue) -> El<'a> {
    let d = &app.design;
    if v.fichiers.is_empty() {
        return text(tr("Aucun fichier de plus de 1 Mo."))
            .size(13)
            .color(d.discret)
            .into();
    }
    column(v.fichiers.iter().map(|f| {
        let mut nom = column![text(f.nom.as_str()).size(13).wrapping(Wrapping::None)];
        if !f.ou.is_empty() {
            nom = nom.push(
                text(f.ou.as_str())
                    .size(11)
                    .color(d.discret)
                    .wrapping(Wrapping::None),
            );
        }
        let dossier = f.chemin.parent().unwrap_or(&f.chemin).to_path_buf();
        ligne(
            app,
            d.types[f.genre as usize],
            nom.into(),
            f.taille,
            (tr("Dossier"), dossier),
            Cible {
                chemin: f.chemin.clone(),
                dossier: false,
            },
            f.jetable,
        )
    }))
    .spacing(10)
    .into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fil_d_ariane() {
        let m = Path::new("/home/moi");
        let noms =
            |p: &str| -> Vec<String> { ariane(Path::new(p), m).into_iter().map(|e| e.0).collect() };
        assert_eq!(noms("/home/moi/a/b"), ["Dossier personnel", "a", "b"]);
        assert_eq!(noms("/usr/lib"), ["/", "usr", "lib"]);
        assert_eq!(noms("/"), ["/"]);
        assert_eq!(ariane(Path::new("/home/moi/a"), m)[1].1, m.join("a"));
    }
}
