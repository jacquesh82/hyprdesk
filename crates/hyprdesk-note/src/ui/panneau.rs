//! Panneau des plugins, à droite de l'éditeur (MLG-714) : un onglet par
//! plugin qui en a un, et la liste des plugins. Le plugin décrit son
//! contenu (blocs) ; ses propositions sont dessinées ici, avec leur
//! différence, avant d'être appliquées.

use hyprdesk_note::ecart::Ecart;
use hyprnote_plugin::{Bloc, Portee, Ton};
use iced::widget::{
    Space, button, column, container, markdown, row, rule, scrollable, text, text_input,
};
use iced::{Alignment, Background, Border, Color, Element, Fill, Font, font};

use super::{MINDLOG, petit};
use crate::app::{App, Message};
use crate::langue::{fr, t};
use crate::plugins::{GESTION, Proposee};

/// Largeur du panneau.
pub fn largeur(fenetre: f32) -> f32 {
    if fenetre < 900.0 { 280.0 } else { 360.0 }
}

pub fn panneau<'a>(app: &'a App, ouvert: &'a str, large: f32) -> Element<'a, Message> {
    let d = &app.design;
    let mut onglets = row![].spacing(4).align_y(Alignment::Center);
    for (id, titre) in app.plugins.avec_panneau() {
        let occupe = app.plugins.panneaux.get(&id).is_some_and(|p| p.occupe);
        let nom = if occupe {
            format!("{titre} …")
        } else {
            titre
        };
        let choisi = id == ouvert;
        onglets = onglets.push(petit(d, nom, choisi, Some(Message::Panneau(Some(id)))));
    }
    onglets = onglets
        .push(petit(
            d,
            t("Plugins"),
            ouvert == GESTION,
            Some(Message::Panneau(Some(GESTION.to_owned()))),
        ))
        .push(Space::new().width(Fill))
        .push(petit(d, "×", false, Some(Message::Panneau(None))));
    let corps = if ouvert == GESTION {
        gestion(app)
    } else {
        contenu(app, ouvert)
    };
    container(
        column![
            onglets,
            scrollable(container(corps).padding([4, 10]).width(Fill))
                .spacing(4)
                .height(Fill)
        ]
        .spacing(8),
    )
    .padding(8)
    .width(large)
    .height(Fill)
    .style(d.carte())
    .into()
}

fn texte<'a>(s: impl text::IntoFragment<'a>, couleur: Color) -> Element<'a, Message> {
    text(s).size(13).color(couleur).into()
}

/// Le panneau d'un plugin : ses propositions, son erreur, ses blocs.
fn contenu<'a>(app: &'a App, id: &'a str) -> Element<'a, Message> {
    let d = &app.design;
    let mut col = column![].spacing(10);
    for (i, p) in app
        .plugins
        .propositions
        .iter()
        .enumerate()
        .filter(|(_, p)| p.plugin == id)
    {
        col = col.push(proposition(app, i, p));
    }
    let Some(pan) = app.plugins.panneaux.get(id) else {
        return col.push(texte(t("Chargement…"), d.discret)).into();
    };
    if let Some(e) = &pan.erreur {
        col = col.push(texte(e.as_str(), d.danger));
    }
    let theme = d.theme();
    let mut style = markdown::Style::from_palette(theme.palette());
    style.font = MINDLOG;
    style.inline_code_color = d.succes;
    style.code_block_font = Font::MONOSPACE;
    let mut md = pan.md.iter();
    for b in &pan.blocs {
        let e: Element<'a, Message> = match b {
            Bloc::Titre(s) => text(s.as_str())
                .size(15)
                .font(Font {
                    weight: font::Weight::Bold,
                    ..MINDLOG
                })
                .into(),
            Bloc::Texte(s, ton) => texte(
                s.as_str(),
                match ton {
                    Ton::Normal => d.encre,
                    Ton::Discret => d.discret,
                    Ton::Erreur => d.danger,
                },
            ),
            Bloc::Markdown(_) => match md.next() {
                Some(c) => markdown::view(c.items(), markdown::Settings::with_text_size(13, style))
                    .map(Message::Lien),
                None => continue,
            },
            Bloc::Boutons(l) => row(l.iter().map(|b| {
                button(text(b.label.as_str()).size(13))
                    .padding([4, 9])
                    .style(if b.principal {
                        Box::new(d.principal()) as Box<dyn Fn(&_, _) -> _>
                    } else {
                        Box::new(d.element(false))
                    })
                    .on_press_maybe(
                        b.actif
                            .then(|| Message::PluginGeste(id.to_owned(), b.id.clone(), None)),
                    )
                    .into()
            }))
            .spacing(4)
            .wrap()
            .into(),
            Bloc::Champ {
                id: champ,
                indication,
                envoyer,
            } => {
                let valeur = pan.champs.get(champ).cloned().unwrap_or_default();
                let envoi = (!valeur.trim().is_empty()).then(|| {
                    Message::PluginGeste(id.to_owned(), champ.clone(), Some(valeur.clone()))
                });
                let (p, c) = (id.to_owned(), champ.clone());
                let mut champ_ = text_input(indication.as_str(), &valeur)
                    .on_input(move |v| Message::PluginChamp(p.clone(), c.clone(), v))
                    .size(14)
                    .padding([6, 8]);
                if let Some(m) = envoi.clone() {
                    champ_ = champ_.on_submit(m);
                }
                let mut r = row![
                    container(champ_.style(d.champ()))
                        .width(Fill)
                        .style(cadre(d.releve, d.trait_))
                ]
                .spacing(6)
                .align_y(Alignment::Center);
                if let Some(e) = envoyer {
                    r = r.push(
                        button(text(e.as_str()).size(13))
                            .padding([5, 10])
                            .style(d.principal())
                            .on_press_maybe(envoi),
                    );
                }
                r.into()
            }
            Bloc::Attente(s) => text(s.as_str())
                .size(13)
                .color(d.accent)
                .font(Font {
                    style: font::Style::Italic,
                    ..MINDLOG
                })
                .into(),
            Bloc::Separateur => rule::horizontal(1).into(),
        };
        col = col.push(e);
    }
    col.into()
}

fn cadre(fond: Color, trait_: Color) -> impl Fn(&iced::Theme) -> container::Style {
    move |_| container::Style {
        background: Some(Background::Color(fond)),
        border: Border {
            color: trait_,
            width: 1.0,
            radius: 8.0.into(),
        },
        ..Default::default()
    }
}

/// Une proposition : ce qu'elle remplace, sa différence, appliquer ou
/// écarter.
fn proposition<'a>(app: &'a App, i: usize, p: &'a Proposee) -> Element<'a, Message> {
    let d = &app.design;
    let portee = match p.p.portee {
        Portee::Selection => t("Remplace la sélection"),
        Portee::Document => t("Remplace tout le document"),
        Portee::Curseur => t("S'insère au curseur"),
    };
    let titre = if p.p.titre.is_empty() {
        t("Proposition")
    } else {
        p.p.titre.as_str()
    };
    let change = p
        .ecarts
        .iter()
        .any(|e| matches!(e, Ecart::Retire(_) | Ecart::Ajoute(_)));
    let mono = |s: String, c: Color| text(s).size(12).font(Font::MONOSPACE).color(c);
    let mut lignes = column![].spacing(1);
    const MAX_LIGNES: usize = 400;
    for e in p.ecarts.iter().take(MAX_LIGNES) {
        let (s, c, fond) = match e {
            Ecart::Egal(l) => (format!("  {l}"), d.discret, None),
            Ecart::Retire(l) => (format!("- {l}"), d.encre, Some(d.danger)),
            Ecart::Ajoute(l) => (format!("+ {l}"), d.encre, Some(d.succes)),
            Ecart::Saut(n) => (
                if fr() {
                    format!("  … {n} ligne(s) inchangée(s)")
                } else {
                    format!("  … {n} unchanged line(s)")
                },
                d.discret,
                None,
            ),
        };
        lignes = lignes.push(
            container(mono(s, c))
                .width(Fill)
                .style(move |_| container::Style {
                    background: fond.map(|f| Background::Color(Color { a: 0.18, ..f })),
                    ..Default::default()
                }),
        );
    }
    if p.ecarts.len() > MAX_LIGNES {
        lignes = lignes.push(mono("  …".into(), d.discret));
    }
    let corps: Element<'a, Message> = if change {
        scrollable(lignes).height(iced::Length::Shrink).into()
    } else {
        texte(t("Rien ne change."), d.discret)
    };
    container(
        column![
            text(titre).size(14).font(Font {
                weight: font::Weight::Bold,
                ..MINDLOG
            }),
            texte(portee, d.discret),
            container(corps)
                .padding(6)
                .width(Fill)
                .max_height(320)
                .style(cadre(d.fond, d.trait_)),
            row![
                button(text(t("Appliquer")).size(13))
                    .padding([5, 12])
                    .style(d.principal())
                    .on_press_maybe(change.then_some(Message::Proposition(i, true))),
                button(text(t("Écarter")).size(13))
                    .padding([5, 12])
                    .style(d.element(false))
                    .on_press(Message::Proposition(i, false)),
            ]
            .spacing(6),
        ]
        .spacing(6),
    )
    .padding(10)
    .width(Fill)
    .style(cadre(
        Color {
            a: 0.12,
            ..d.accent
        },
        d.accent,
    ))
    .into()
}

/// La liste des plugins : activer, couper, ce qu'ils peuvent faire.
/// Fiche de l'explorateur : plugin intégré, écrit en Rust avec les
/// composants de HyprFiles (MLG-720).
fn explorateur(app: &App) -> Element<'_, Message> {
    let d = &app.design;
    let allume = app.config.explorateur;
    let bouton = button(text(if allume { t("Couper") } else { t("Activer") }).size(13))
        .padding([4, 10])
        .style(if allume {
            Box::new(d.element(true)) as Box<dyn Fn(&_, _) -> _>
        } else {
            Box::new(d.principal())
        })
        .on_press(Message::Fichiers(crate::app::Geste::Activer(!allume)));
    let mut fiche = column![
        row![
            text(t("Explorateur de fichiers")).size(14).font(Font {
                weight: font::Weight::Bold,
                ..MINDLOG
            }),
            Space::new().width(Fill),
            bouton,
        ]
        .align_y(Alignment::Center),
        texte(t("intégré à HyprNote, avec les composants de HyprFiles"), d.discret),
        texte(
            t("Parcourt les dossiers dans le volet de gauche (onglet Fichiers) : ouvrir dans un onglet, créer, renommer, mettre à la corbeille, glisser vers d'autres applications."),
            d.encre,
        ),
        texte(format!("• {}", t("Lire et modifier les fichiers que vous choisissez")), d.discret),
    ]
    .spacing(4);
    if allume {
        fiche = fiche.push(petit(
            d,
            format!("{}  (ctrl+shift+e)", t("Montrer les fichiers")),
            false,
            Some(Message::Fichiers(crate::app::Geste::Vue(
                crate::config::Vue::Fichiers,
            ))),
        ));
    }
    container(fiche)
        .padding(10)
        .width(Fill)
        .style(cadre(d.releve, d.trait_))
        .into()
}

fn gestion(app: &App) -> Element<'_, Message> {
    let d = &app.design;
    let reg = &app.plugins.registre;
    let mut col = column![texte(
        t("Les plugins ajoutent des fonctions à HyprNote. Les vôtres vont dans ~/.config/hyprnote/plugins ; ils n'agissent qu'avec les permissions affichées, et une modification vous est toujours proposée avant d'être appliquée."),
        d.discret
    )]
    .spacing(12);
    col = col.push(explorateur(app));
    for p in &reg.plugins {
        let nom = p
            .manifest
            .as_ref()
            .map(|m| m.name.clone())
            .unwrap_or_else(|_| p.id.clone());
        let allume = reg.enabled(p);
        let origine = match &p.path {
            None => t("livré avec HyprNote").to_owned(),
            Some(f) => f.display().to_string(),
        };
        let mut fiche = column![
            row![
                text(nom).size(14).font(Font {
                    weight: font::Weight::Bold,
                    ..MINDLOG
                }),
                Space::new().width(Fill),
                button(text(if allume { t("Couper") } else { t("Activer") }).size(13))
                    .padding([4, 10])
                    .style(if allume {
                        Box::new(d.element(true)) as Box<dyn Fn(&_, _) -> _>
                    } else {
                        Box::new(d.principal())
                    })
                    .on_press(Message::PluginActiver(p.id.clone(), !allume)),
            ]
            .align_y(Alignment::Center),
            texte(origine, d.discret),
        ]
        .spacing(4);
        if let Ok(m) = &p.manifest {
            if !m.description.is_empty() {
                fiche = fiche.push(texte(m.description.as_str(), d.encre));
            }
            for perm in &m.permissions {
                fiche = fiche.push(texte(format!("• {}", perm.label(fr())), d.discret));
            }
            if allume && !m.actions.is_empty() {
                fiche = fiche.push(
                    row(m.actions.iter().map(|a| {
                        let nom = match &a.key {
                            Some(k) => format!("{}  ({k})", a.label),
                            None => a.label.clone(),
                        };
                        petit(
                            d,
                            nom,
                            false,
                            Some(Message::PluginAction(p.id.clone(), a.id.clone())),
                        )
                    }))
                    .spacing(4)
                    .wrap(),
                );
            }
        }
        if p.replaces {
            fiche = fiche.push(texte(t("Remplace le plugin livré du même nom."), d.alerte));
        }
        if reg.wants_more(p) {
            fiche = fiche.push(texte(
                t("Demande plus de permissions qu'accordé : coupez puis réactivez-le."),
                d.alerte,
            ));
        }
        if let Some(e) = app.plugins.erreur_de(p) {
            fiche = fiche.push(texte(e, d.danger));
        }
        col = col.push(
            container(fiche)
                .padding(10)
                .width(Fill)
                .style(cadre(d.releve, d.trait_)),
        );
    }
    col.push(
        row![
            petit(
                d,
                t("Dossier des plugins"),
                false,
                Some(Message::PluginsDossier)
            ),
            petit(d, t("Relire"), false, Some(Message::PluginsRelire)),
        ]
        .spacing(6),
    )
    .into()
}
