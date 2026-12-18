//! Vue d'un gros fichier en lecture (MLG-711) : les segments à l'écran,
//! colorés comme dans l'éditeur, numéros de ligne, retour à la ligne, barre
//! de défilement, recherche et accès à une ligne.

use iced::widget::text::Span;
use iced::widget::{
    Space, column, container, mouse_area, responsive, rich_text, row, scrollable, span, text,
    text_input, vertical_slider,
};
use iced::{Alignment, Background, Color, Element, Fill, Font, Length, mouse};

use super::{MINDLOG, petit};
use crate::app::{App, CHAMP_LIGNE, CHAMP_MOTIF, GesteLecture as Geste, Lecture, Message};
use crate::coloration::{self, Genre};
use crate::langue::{fr, t, tf};
use hyprdesk_note::gros::Segment;
use hyprdesk_note::syntaxe::{self, Etat, Langage};

fn geste(g: Geste) -> Message {
    Message::Lecture(g)
}

/// Taille d'un fichier, lisible.
pub fn octets(n: u64) -> String {
    let (u, s) = if fr() {
        (["o", "Ko", "Mo", "Go", "To"], ",")
    } else {
        (["B", "KB", "MB", "GB", "TB"], ".")
    };
    let mut v = n as f64;
    let mut i = 0;
    while v >= 1024.0 && i < u.len() - 1 {
        v /= 1024.0;
        i += 1;
    }
    if i == 0 {
        format!("{n} {}", u[0])
    } else {
        format!("{:.1} {}", v, u[i]).replace('.', s)
    }
}

/// Les boutons au-dessus du texte.
pub fn outils(app: &App) -> Element<'_, Message> {
    let d = &app.design;
    let Some(l) = &app.lecture else {
        return Space::new().into();
    };
    let libre = l.ecriture.is_none();
    let si = |ok: bool, g: Geste| (ok && libre).then_some(geste(g));
    row![
        petit(d, t("Modifier"), false, si(true, Geste::Modifier)),
        petit(
            d,
            t("Annuler"),
            false,
            si(l.doc.peut_annuler(), Geste::Annuler)
        ),
        petit(
            d,
            t("Refaire"),
            false,
            si(l.doc.peut_refaire(), Geste::Refaire)
        ),
        petit(
            d,
            t("Enregistrer"),
            false,
            (l.doc.modifie() && libre).then_some(Message::Enregistrer)
        ),
        petit(d, t("Chercher"), false, Some(geste(Geste::Chercher))),
        petit(
            d,
            t("Aller à la ligne"),
            false,
            Some(geste(Geste::VersLigne))
        ),
        petit(d, t("Numéros"), app.config.numeros, Some(Message::Numeros)),
        petit(
            d,
            t("À la ligne"),
            app.config.retour,
            Some(Message::RetourLigne)
        ),
    ]
    .spacing(2)
    .wrap()
    .into()
}

/// Au-dessus de l'éditeur, quand il tient un passage du gros fichier.
pub fn bandeau_edition(app: &App) -> Option<Element<'_, Message>> {
    let d = &app.design;
    let l = app.lecture.as_ref()?;
    let e = l.edition.as_ref()?;
    let premiere = e.passage.ligne + 1;
    let derniere = premiere + e.passage.texte.matches('\n').count() as u64;
    let quoi = if premiere == derniere {
        tf("Ligne {} du fichier, dans l'éditeur", &[&premiere])
    } else {
        tf(
            "Lignes {} à {} du fichier, dans l'éditeur",
            &[&premiere, &derniere],
        )
    };
    let mut col = column![
        container(
            row![
                text(quoi).size(14),
                Space::new().width(Fill),
                petit(d, t("Abandonner"), false, Some(geste(Geste::Abandonner))),
                petit(d, t("Terminer"), false, Some(geste(Geste::Terminer))),
            ]
            .spacing(8)
            .align_y(Alignment::Center),
        )
        .padding([8, 12])
        .width(Fill)
        .style(d.bandeau()),
    ]
    .spacing(6);
    if let Some(m) = &l.message {
        col = col.push(text(m.as_str()).size(13).color(d.discret));
    }
    Some(col.into())
}

/// État de la barre du bas.
pub fn statut(l: &Lecture) -> String {
    if let Some(e) = &l.ecriture {
        let pc = e.ecrits.load(std::sync::atomic::Ordering::Relaxed) as f64 * 100.0
            / e.total.max(1) as f64;
        tf("Enregistrement… {} %", &[&(pc as u32)])
    } else if l.edition.is_some() {
        t("Terminer (Échap) rend le passage au fichier ; Ctrl+S l'enregistre").into()
    } else if l.doc.modifie() {
        let n = l.doc.retouches();
        tf(
            "{} modification(s) en attente : Ctrl+S pour enregistrer",
            &[&n],
        )
    } else {
        t("Gros fichier : seul l'écran est en mémoire").into()
    }
}

/// Barre de recherche et d'accès à une ligne, bandeau de changement.
pub fn barres(app: &App) -> Option<Element<'_, Message>> {
    let d = &app.design;
    let l = app.lecture.as_ref()?;
    let mut col = column![].spacing(6);
    if l.change {
        col = col.push(
            container(
                row![
                    text(if l.doc.modifie() {
                        t("Ce fichier a changé sur le disque : le relire perd vos modifications en attente.")
                    } else {
                        t("Ce fichier a changé sur le disque depuis son ouverture.")
                    })
                    .size(14),
                    Space::new().width(Fill),
                    petit(d, t("Relire"), false, Some(geste(Geste::Relire))),
                ]
                .spacing(8)
                .align_y(Alignment::Center),
            )
            .padding([8, 12])
            .width(Fill)
            .style(d.bandeau()),
        );
    }
    if l.cherche {
        let etat = if l.en_cours {
            t("Recherche…").to_owned()
        } else {
            String::new()
        };
        col = col.push(
            container(
                row![
                    text_input(t("Rechercher dans le fichier"), &l.motif)
                        .id(CHAMP_MOTIF)
                        .on_input(|m| geste(Geste::Motif(m)))
                        .on_submit(geste(Geste::Occurrence(true)))
                        .size(14)
                        .padding([4, 6])
                        .style(d.champ()),
                    text(etat).size(13).color(d.discret),
                    petit(
                        d,
                        t("Précédent"),
                        false,
                        Some(geste(Geste::Occurrence(false)))
                    ),
                    petit(d, t("Suivant"), false, Some(geste(Geste::Occurrence(true)))),
                    text_input(t("Ligne"), &l.ligne)
                        .id(CHAMP_LIGNE)
                        .on_input(|s| geste(Geste::Ligne(s)))
                        .on_submit(geste(Geste::AllerLigne))
                        .size(14)
                        .padding([4, 6])
                        .width(110)
                        .style(d.champ()),
                    petit(d, t("Fermer"), false, Some(Message::Echap)),
                ]
                .spacing(6)
                .align_y(Alignment::Center),
            )
            .padding([4, 6])
            .style(d.carte()),
        );
    }
    if let Some(m) = &l.message {
        col = col.push(text(m.as_str()).size(13).color(d.discret));
    }
    Some(col.into())
}

/// État du pied de page : avancement de l'index, ou lignes et taille.
pub fn pied(l: &Lecture) -> String {
    let e = &l.etat;
    let taille = octets(l.doc.taille());
    if let Some(err) = &e.erreur {
        return tf("Index interrompu : {}", &[err]);
    }
    if e.fini {
        tf("{} lignes, {}", &[&e.lignes, &taille])
    } else {
        let pc = (e.lus as f64 * 100.0 / l.doc.lecteur.taille.max(1) as f64) as u32;
        tf(
            "Indexation {} % : {} lignes vues, {}",
            &[&pc, &e.lignes, &taille],
        )
    }
}

/// Le texte : segments à l'écran, barre de défilement à droite.
pub fn vue(app: &App) -> Element<'_, Message> {
    let Some(l) = &app.lecture else {
        return Space::new().into();
    };
    let taille = app.config.taille;
    let haut = taille * 1.5;
    let texte = responsive(move |place| {
        let n = ((place.height - 24.0) / haut).floor().max(1.0) as usize;
        lignes(app, l, n, place.width)
    });
    let zone = mouse_area(container(texte).padding([12, 16]).width(Fill).height(Fill)).on_scroll(
        move |delta| {
            let n = match delta {
                mouse::ScrollDelta::Lines { y, .. } => -y * 3.0,
                mouse::ScrollDelta::Pixels { y, .. } => -y / haut,
            };
            geste(Geste::Defiler(n))
        },
    );
    let max = l.dernier() as f64;
    let mut r = row![zone].height(Fill);
    if max > 0.0 {
        let valeur = (max - l.premier as f64).clamp(0.0, max);
        r = r.push(
            container(
                vertical_slider(0.0..=max, valeur, move |v| {
                    geste(Geste::Aller((max - v).max(0.0) as u64))
                })
                .step(1.0)
                .height(Fill),
            )
            .padding([12, 6]),
        );
    }
    r.into()
}

/// Les segments qui tiennent dans `n` lignes d'écran : avec le retour à
/// la ligne, un long segment en prend plusieurs. Ne compose que ceux-là.
fn lignes<'a>(app: &'a App, l: &'a Lecture, n: usize, largeur: f32) -> Element<'a, Message> {
    let d = &app.design;
    let taille = app.config.taille;
    let langage = app
        .note
        .chemin
        .as_deref()
        .map_or(Langage::Texte, Langage::du_chemin);
    let police = if app.config.chasse_fixe || langage.structure() {
        Font::MONOSPACE
    } else {
        MINDLOG
    };
    // Largeur des numéros : celle du plus grand.
    let chiffres = l
        .fenetre
        .iter()
        .take(n)
        .map(|s| (s.ligne + 1).to_string().len())
        .max()
        .unwrap_or(1)
        .max(3);
    let large = chiffres as f32 * taille * 0.62 + 8.0;
    let retour = app.config.retour;
    let mut col = column![].spacing(0);
    if l.fenetre.is_empty() {
        let vide = if l.etat.fini {
            t("Fichier vide")
        } else {
            t("Lecture…")
        };
        col = col.push(text(vide).size(taille).color(d.discret));
    }
    // Caractères par ligne d'écran, pour estimer ce qu'un segment occupe.
    let num = 13.0
        + if app.config.numeros {
            large + 10.0
        } else {
            0.0
        };
    // Chasse fixe : 0,6 cadratin ; police proportionnelle : moins, en moyenne.
    let chasse = if police == Font::MONOSPACE { 0.6 } else { 0.5 };
    let par_ligne = ((largeur - 32.0 - num) / (taille * chasse)).max(10.0) as usize;
    // `montres` : ce qui tient à coup sûr ; deux de plus, rognés par le
    // cadre, pour ne pas laisser de blanc quand l'estimation se trompe.
    let (mut occupees, mut montres, mut rendus) = (0, 0, 0);
    // Sans retour à la ligne, le texte défile de côté : une largeur « Fill »
    // y serait infinie et rien ne s'afficherait. Les lignes prennent celle
    // de la plus longue à l'écran (le fond de la sélection les couvre).
    let large_ligne = if retour {
        Length::Fill
    } else {
        let plus_longue = l
            .fenetre
            .iter()
            .take(n + 2)
            .map(|s| s.texte.chars().count())
            .max()
            .unwrap_or(0);
        Length::Fixed((plus_longue as f32 * taille * 0.62 + num + 8.0).max(largeur - 32.0))
    };
    for s in &l.fenetre {
        if occupees >= n {
            if rendus >= montres + 2 {
                break;
            }
        } else {
            montres += 1;
        }
        rendus += 1;
        occupees += if retour {
            s.texte.chars().count().div_ceil(par_ligne).max(1)
        } else {
            1
        };
        // Un trait d'accent devant ce qui attend d'être enregistré.
        let trait_ = s.modifie.then_some(Background::Color(d.accent));
        let mut r = row![
            container(Space::new())
                .width(3)
                .height(Length::Fixed(taille * 1.5))
                .style(move |_| container::Style {
                    background: trait_,
                    ..Default::default()
                })
        ]
        .spacing(10);
        if app.config.numeros {
            let num = if s.suite {
                "↪".to_owned()
            } else {
                (s.ligne + 1).to_string()
            };
            r = r.push(
                text(num)
                    .size(taille * 0.8)
                    .line_height(1.5 * 1.25)
                    .font(Font::MONOSPACE)
                    .color(if s.modifie { d.accent } else { d.discret })
                    .width(large)
                    .align_x(iced::alignment::Horizontal::Right),
            );
        }
        let corps = rich_text(spans(app, l, s, langage, police))
            .size(taille)
            .line_height(1.5)
            .font(police)
            .wrapping(if retour {
                text::Wrapping::WordOrGlyph
            } else {
                text::Wrapping::None
            });
        r = r.push(corps);
        let choisi = l
            .selection
            .is_some_and(|(a, b)| a <= s.numero && s.numero <= b);
        let fond = choisi.then_some(Background::Color(Color {
            a: 0.35,
            ..d.accent
        }));
        col = col.push(
            mouse_area(
                container(r)
                    .width(large_ligne)
                    .style(move |_| container::Style {
                        background: fond,
                        ..Default::default()
                    }),
            )
            .on_press(geste(Geste::Clic(s.numero))),
        );
    }
    // Ce que l'écran montre : le pas de Page↓ et la fin du défilement.
    l.visibles.set(montres.max(1));
    if retour {
        container(col).clip(true).height(Fill).into()
    } else {
        // Sans retour à la ligne : on glisse de côté pour lire la suite.
        scrollable(col)
            .direction(scrollable::Direction::Horizontal(
                scrollable::Scrollbar::new().spacing(4),
            ))
            .height(Fill)
            .into()
    }
}

/// Les morceaux colorés d'un segment : syntaxe, puis occurrences du motif
/// (la courante plus marquée).
fn spans<'a>(
    app: &App,
    l: &Lecture,
    s: &Segment,
    langage: Langage,
    police: Font,
) -> Vec<Span<'a, (), Font>> {
    let texte = s.texte.as_str();
    // Un genre par octet ; `None` : la couleur du texte.
    let mut genre: Vec<Option<Genre>> = vec![None; texte.len()];
    if langage.structure() {
        let mut jetons = Vec::new();
        syntaxe::ligne(langage, Etat::Rien, texte, &mut jetons);
        for (r, j) in jetons {
            let g = match app.design.syntaxe {
                Some(c) => Genre::Teinte(j, c.couleur(j)),
                None => Genre::Syntaxe(j),
            };
            for x in &mut genre[r.start.min(texte.len())..r.end.min(texte.len())] {
                *x = Some(g);
            }
        }
    }
    if !l.motif.is_empty() && l.motif.len() <= texte.len() {
        let m = l.motif.to_ascii_lowercase();
        let bas = texte.to_ascii_lowercase();
        let courant = l.trouve.map(|(o, _)| o);
        let mut i = 0;
        while let Some(k) = bas[i..].find(&m) {
            let a = i + k;
            let o = s.decalage + a as u64;
            let g = if courant == Some(o) {
                Genre::Courant
            } else {
                Genre::Trouve
            };
            for x in &mut genre[a..a + m.len()] {
                *x = Some(g);
            }
            i = a + m.len().max(1);
            if i >= bas.len() {
                break;
            }
        }
    }
    let theme = app.theme();
    let mut v = Vec::new();
    let mut debut = 0;
    while debut < texte.len() {
        let g = genre[debut];
        let mut fin = debut + 1;
        while fin < texte.len() && (genre[fin] == g || !texte.is_char_boundary(fin)) {
            fin += 1;
        }
        let morceau = texte[debut..fin].to_owned();
        let mut sp: Span<'a, (), Font> = span(morceau);
        if let Some(g) = g {
            let f = coloration::format(&g, &theme);
            if let Some(c) = f.color {
                sp = sp.color(c);
            }
            sp = sp.font(f.font.unwrap_or(police));
        }
        v.push(sp);
        debut = fin;
    }
    v
}
