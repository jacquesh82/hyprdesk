//! Vues de HyprNote : la liste des notes, l'éditeur, l'aperçu.

pub mod apercu;
pub mod editeur;
pub mod fichiers;
pub mod lecture;
pub mod panneau;
pub mod selection;
pub mod style;

use std::time::SystemTime;

use editeur::{Action, Binding, Edit};
use hyprdesk_note::depot::{self, Erreur};
use hyprdesk_note::texte::Prefixe;
use iced::widget::{
    Space, button, column, container, mouse_area, opaque, pin, responsive, row, rule, scrollable,
    stack, text, text_input,
};
use iced::{Alignment, Element, Fill, Font, Length, Padding, keyboard};

use crate::app::{
    App, CHAMP_NOTE, CHAMP_NOTES, Chemin, Commande, Conflit, Copie, EDITEUR, Message, Reponse,
    Sens, Suite, chemin_de, formatable,
};
use crate::coloration::{self, Coloration, Reglages};
use crate::config::Affichage;
use crate::langue::{fr, t, tf};
use style::Design;

pub(crate) const MINDLOG: Font = Font::with_name("Mindlog");

pub fn vue(app: &App) -> Element<'_, Message> {
    let fond = app.design.fond;
    let corps = responsive(|taille| {
        // Panneau des plugins à droite (MLG-714), s'il reste de la place
        // pour écrire.
        let ouvert = app
            .config
            .panneau
            .as_deref()
            .filter(|_| taille.width >= 620.0);
        let large = ouvert.map_or(0.0, |_| panneau::largeur(taille.width));
        let note = note(
            app,
            taille.width - if large > 0.0 { large + 12.0 } else { 0.0 },
        );
        let mut r = row![].spacing(12);
        if app.config.volet {
            let l = if taille.width < 720.0 { 190.0 } else { 250.0 };
            r = r.push(volet(app, l));
        }
        r = r.push(note);
        if let Some(o) = ouvert {
            r = r.push(panneau::panneau(app, o, large));
        }
        r.into()
    });
    let page = container(corps)
        .padding(12)
        .width(Fill)
        .height(Fill)
        .style(move |_| container::Style {
            background: Some(fond.into()),
            ..Default::default()
        });
    // Toujours une pile : changer de racine ferait oublier à iced l'état de
    // la page (défilement et sélection de l'aperçu).
    let mut pile = stack![page];
    if app.dialogue.is_some() {
        pile = pile.push(opaque(dialogue(app)));
    } else if let Some(p) = app.menu_editeur {
        pile = pile.push(calque_menu(p, || menu_editeur(app)));
    } else if let Some((p, bloc)) = app.menu_apercu() {
        pile = pile.push(calque_menu(p, move || apercu::menu(app, bloc)));
    }
    pile.into()
}

// ---- Menu contextuel de l'éditeur (MLG-728 à MLG-731) ----

const LARGEUR_MENU: f32 = 290.0;

/// Le menu au point du clic droit, gardé dans la fenêtre ; un clic
/// ailleurs le ferme.
fn calque_menu<'a>(
    p: iced::Point,
    menu: impl Fn() -> (Element<'a, Message>, f32) + 'a,
) -> Element<'a, Message> {
    let fermer = Message::Commande(Commande::FermerMenu);
    responsive(move |taille| {
        let (carte, hauteur) = menu();
        let x = p.x.min(taille.width - LARGEUR_MENU - 4.0).max(4.0);
        let y = if p.y + hauteur > taille.height - 4.0 {
            (p.y - hauteur).max(4.0)
        } else {
            p.y
        };
        stack![
            mouse_area(Space::new().width(Fill).height(Fill))
                .on_press(fermer.clone())
                .on_right_press(fermer.clone()),
            pin(opaque(carte)).x(x).y(y),
        ]
        .into()
    })
    .into()
}

/// Un menu en construction, et sa hauteur (pour l'ouvrir vers le haut près
/// du bas).
pub(crate) struct Carte<'a> {
    design: &'a Design,
    lignes: Vec<Element<'a, Message>>,
    hauteur: f32,
}

impl<'a> Carte<'a> {
    pub(crate) fn new(design: &'a Design) -> Self {
        Self {
            design,
            lignes: Vec::new(),
            hauteur: 10.0,
        }
    }

    fn pousser(&mut self, e: impl Into<Element<'a, Message>>) {
        self.lignes.push(e.into());
    }

    pub(crate) fn entree(&mut self, nom: &'a str, raccourci: &'a str, m: Option<Message>) {
        self.hauteur += 27.0;
        let d = self.design;
        self.pousser(
            button(
                row![
                    text(nom).size(13).wrapping(text::Wrapping::None),
                    Space::new().width(Fill),
                    text(raccourci).size(12).color(d.discret),
                ]
                .spacing(18)
                .align_y(Alignment::Center),
            )
            .width(Fill)
            .padding([4, 10])
            .style(d.element(false))
            .on_press_maybe(m),
        );
    }

    pub(crate) fn trait_(&mut self) {
        self.hauteur += 8.0;
        self.pousser(container(rule::horizontal(1)).padding([3, 6]));
    }

    /// Une remarque, sans geste.
    fn note(&mut self, s: &'a str) {
        self.hauteur += 20.0;
        let encre = self.design.discret;
        self.pousser(container(text(s).size(11).color(encre)).padding([2, 10]));
    }

    pub(crate) fn finir(self) -> (Element<'a, Message>, f32) {
        let carte = container(column(self.lignes).spacing(1))
            .padding(4)
            .width(LARGEUR_MENU)
            .style(self.design.carte());
        (carte.into(), self.hauteur)
    }
}

fn menu_editeur(app: &App) -> (Element<'_, Message>, f32) {
    let cmd = Message::Commande;
    let mut m = Carte::new(&app.design);
    let sel = app.selection_non_vide();
    m.entree(
        t("Annuler"),
        "Ctrl+Z",
        app.historique.peut_annuler().then_some(Message::Annuler),
    );
    m.entree(
        t("Rétablir"),
        "Ctrl+Maj+Z",
        app.historique.peut_retablir().then_some(Message::Retablir),
    );
    m.trait_();
    // « Couper » veut déjà dire « éteindre » (panneau des plugins) dans la
    // table des traductions : le libellé de l'édition se donne ici.
    let couper = if fr() { "Couper" } else { "Cut" };
    m.entree(couper, "Ctrl+X", sel.then(|| cmd(Commande::Couper)));
    m.entree(t("Copier"), "Ctrl+C", sel.then(|| cmd(Commande::Copier)));
    m.entree(t("Coller"), "Ctrl+V", Some(cmd(Commande::Coller)));
    m.trait_();
    // Sans rien sélectionner (MLG-741).
    let partie = |c| Some(cmd(Commande::CopierPartie(c)));
    if app.a_des_blocs() {
        m.entree(t("Copier le bloc"), "", partie(Copie::Bloc(None)));
    }
    if app.note.markdown {
        m.entree(t("Copier la section"), "", partie(Copie::Section(None)));
    }
    m.entree(
        t("Copier tout le document"),
        "Ctrl+Maj+C",
        partie(Copie::Document),
    );
    m.trait_();
    m.entree(
        t("Tout sélectionner"),
        "Ctrl+A",
        Some(cmd(Commande::ToutSelectionner)),
    );
    let l = app.langage();
    let chemin = chemin_de(l);
    if chemin.is_some() || formatable(l) {
        m.trait_();
    }
    if let Some(c) = chemin {
        let nom = match c {
            Chemin::Json => t("Copier le chemin JSON"),
            Chemin::Xpath => t("Copier le XPath"),
        };
        m.entree(nom, "", Some(cmd(Commande::CopierChemin)));
    }
    if formatable(l) {
        m.entree(
            t("Format automatique"),
            "Ctrl+Maj+I",
            Some(cmd(Commande::Reformater)),
        );
    }
    // La sélection verticale n'a pas d'entrée : son geste se dit ici.
    m.trait_();
    m.note(t("Sélection verticale : Alt + glisser"));
    m.finir()
}

pub(crate) fn petit<'a>(
    d: &Design,
    nom: impl text::IntoFragment<'a>,
    choisi: bool,
    m: Option<Message>,
) -> Element<'a, Message> {
    button(text(nom).size(13).wrapping(text::Wrapping::None))
        .padding([4, 9])
        .style(d.element(choisi))
        .on_press_maybe(m)
        .into()
}

// ---- Onglets ----

/// Un onglet par note ouverte dans la fenêtre (affichée dès le deuxième).
fn onglets(app: &App) -> Element<'_, Message> {
    let d = &app.design;
    let mut r = row![].spacing(4).align_y(Alignment::Center);
    for (i, (nom, modifiee)) in app.titres().into_iter().enumerate() {
        let choisi = i == app.actif;
        let mut nom: String = nom.chars().take(28).collect();
        if modifiee {
            nom.insert_str(0, "● ");
        }
        let onglet = row![
            button(text(nom).size(13).wrapping(text::Wrapping::None))
                .padding([4, 9])
                .style(d.element(choisi))
                .on_press(Message::Onglet(i)),
            button(text("×").size(13).line_height(1.0))
                .padding([4, 6])
                .style(d.element(false))
                .on_press(Message::FermerOnglet(i)),
        ]
        .align_y(Alignment::Center);
        r = r.push(onglet);
    }
    r = r.push(
        button(text("+").size(14).line_height(1.0))
            .padding([4, 9])
            .style(d.element(false))
            .on_press(Message::NouvelOnglet),
    );
    r.wrap().vertical_spacing(4).into()
}

// ---- Liste ----

fn volet(app: &App, largeur: f32) -> Element<'_, Message> {
    let d = &app.design;
    // Notes et Plan (MLG-742) toujours ; l'explorateur (plugin intégré,
    // MLG-720) y ajoute Fichiers et Recherche.
    use crate::config::Vue;
    let explorateur = app.config.explorateur;
    let vue = match app.config.vue {
        Vue::Fichiers | Vue::Recherche if !explorateur => Vue::Notes,
        v => v,
    };
    // Serrés : les quatre tiennent sur un rang.
    let onglet = |nom, v| {
        button(text(nom).size(13).wrapping(text::Wrapping::None))
            .padding([4, 5])
            .style(d.element(vue == v))
            .on_press(Message::Fichiers(crate::app::Geste::Vue(v)))
    };
    let mut bascule = row![onglet(t("Notes"), Vue::Notes), onglet(t("Plan"), Vue::Plan)];
    if explorateur {
        bascule = bascule
            .push(onglet(t("Fichiers"), Vue::Fichiers))
            .push(onglet(t("Recherche"), Vue::Recherche));
    }
    let bascule = bascule.wrap();
    let explorateur = if app.voit_fichiers() {
        Some(fichiers::fichiers(app))
    } else if app.voit_recherche() {
        Some(fichiers::recherche(app))
    } else if app.voit_plan() {
        Some(apercu::plan(app))
    } else {
        None
    };
    if let Some(e) = explorateur {
        return container(column![bascule, e].spacing(10))
            .padding(12)
            .width(Length::Fixed(largeur))
            .height(Fill)
            .style(d.carte())
            .into();
    }
    let tete = row![
        Space::new().width(Fill),
        button(text(t("Onglet")).size(13))
            .padding([4, 8])
            .style(d.element(false))
            .on_press(Message::NouvelOnglet),
        button(text(t("Fenêtre")).size(13))
            .padding([4, 8])
            .style(d.element(false))
            .on_press(Message::NouvelleFenetre),
        button(text("+").size(18).line_height(1.0))
            .padding([3, 10])
            .style(d.principal())
            .on_press(Message::Aller(Suite::Nouvelle)),
    ]
    .spacing(4)
    .align_y(Alignment::Center);
    let champ = container(
        text_input(t("Rechercher dans les notes"), &app.requete)
            .id(CHAMP_NOTES)
            .on_input(Message::Requete)
            .size(14)
            .padding([6, 8])
            .style(d.champ()),
    )
    .style(d.carte());
    let maintenant = SystemTime::now();
    let ligne = |chemin: &std::path::Path, dessous: String| {
        let choisie = app.note.chemin.as_deref() == Some(chemin);
        let une = |s: text::Text<'static>| s.wrapping(text::Wrapping::None);
        button(
            column![
                une(text(depot::nom(chemin)).size(14)),
                une(text(dessous).size(12).color(d.discret)),
            ]
            .spacing(1),
        )
        .clip(true)
        .width(Fill)
        .padding([6, 8])
        .style(d.element(choisie))
        .on_press(Message::Aller(Suite::Ouvrir(chemin.to_path_buf())))
        .into()
    };
    let lignes: Vec<Element<'_, Message>> = match &app.trouvees {
        Some(l) => l
            .iter()
            .map(|r| ligne(&r.chemin, r.extrait.clone()))
            .collect(),
        None => app
            .notes
            .iter()
            .map(|n| {
                let quand = il_y_a(n.modifiee, maintenant);
                let s = if n.dossier.is_empty() {
                    quand
                } else {
                    format!("{} · {quand}", n.dossier)
                };
                ligne(&n.chemin, s)
            })
            .collect(),
    };
    let liste: Element<'_, Message> = if lignes.is_empty() {
        let s = if app.trouvees.is_some() {
            t("Aucune note trouvée")
        } else {
            t("Aucune note. Écrivez : la note se crée d'elle-même.")
        };
        container(text(s).size(13).color(d.discret))
            .padding(8)
            .height(Fill)
            .into()
    } else {
        scrollable(column(lignes).spacing(2).padding(Padding::ZERO.right(8)))
            .height(Fill)
            .into()
    };
    let pied = petit(
        d,
        t("Ouvrir le dossier"),
        false,
        Some(Message::OuvrirDossier),
    );
    container(column![bascule, tete, champ, liste, pied].spacing(10))
        .padding(12)
        .width(Length::Fixed(largeur))
        .height(Fill)
        .style(d.carte())
        .into()
}

/// Âge d'une note ; au-delà d'un mois, sa date.
fn il_y_a(t0: SystemTime, maintenant: SystemTime) -> String {
    let s = maintenant
        .duration_since(t0)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    match s {
        0..60 => t("à l'instant").into(),
        60..3600 => tf("il y a {} min", &[&(s / 60)]),
        3600..86_400 => tf("il y a {} h", &[&(s / 3600)]),
        86_400..2_592_000 => tf("il y a {} j", &[&(s / 86_400)]),
        _ => {
            let jours = t0
                .duration_since(SystemTime::UNIX_EPOCH)
                .map_or(0, |d| d.as_secs() / 86_400);
            let (a, m, j) = date(jours);
            format!("{a}-{m:02}-{j:02}")
        }
    }
}

/// Année, mois, jour depuis le nombre de jours écoulés (calendrier
/// grégorien, algorithme de Howard Hinnant).
fn date(jours: u64) -> (u64, u64, u64) {
    let z = jours + 719_468;
    let ere = z / 146_097;
    let doe = z % 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (
        yoe + ere * 400 + u64::from(m <= 2),
        m,
        doy - (153 * mp + 2) / 5 + 1,
    )
}

// ---- Note ----

fn note(app: &App, largeur: f32) -> Element<'_, Message> {
    let d = &app.design;
    let md = app.note.markdown;
    let affichage = if md {
        app.config.affichage
    } else {
        Affichage::Edition
    };
    let place = largeur - if app.config.volet { 250.0 } else { 0.0 };
    let mut col = column![].spacing(8);
    if app.onglets.len() > 1 {
        col = col.push(onglets(app));
    }
    col = col.push(tete(app, place > 560.0));
    // Un gros fichier (MLG-711) : le lecteur, ou (MLG-712) un passage dans
    // l'éditeur, sous un bandeau.
    if let Some(b) = lecture::bandeau_edition(app) {
        col = col.push(b);
    }
    if app.lecture.as_ref().is_some_and(|l| l.edition.is_none()) {
        col = col.push(lecture::outils(app));
        if let Some(e) = &app.erreur {
            col = col.push(text(e.as_str()).size(13).color(d.danger));
        }
        if let Some(b) = lecture::barres(app) {
            col = col.push(b);
        }
        return col
            .push(feuille(d, lecture::vue(app)))
            .push(pied(app))
            .width(Fill)
            .into();
    }
    if affichage != Affichage::Lecture {
        col = col.push(outils(app));
    }
    if let Some(c) = &app.conflit {
        col = col.push(bandeau(d, c));
    }
    if let Some(e) = &app.erreur {
        col = col.push(text(e.as_str()).size(13).color(d.danger));
    }
    if app.recherche.is_some() {
        col = col.push(barre_recherche(app));
    }
    let corps: Element<'_, Message> = match affichage {
        Affichage::Edition => feuille(d, editeur(app)),
        Affichage::Lecture => feuille(d, apercu::apercu(app)),
        // Côte à côte si la place le permet, sinon l'un sous l'autre.
        Affichage::Double if place > 560.0 => {
            row![feuille(d, editeur(app)), feuille(d, apercu::apercu(app))]
                .spacing(10)
                .into()
        }
        Affichage::Double => column![feuille(d, editeur(app)), feuille(d, apercu::apercu(app))]
            .spacing(10)
            .into(),
    };
    col.push(corps).push(pied(app)).width(Fill).into()
}

fn feuille<'a>(d: &Design, e: Element<'a, Message>) -> Element<'a, Message> {
    container(e)
        .width(Fill)
        .height(Fill)
        .style(d.carte())
        .into()
}

/// Nom de la note et façon de la voir ; sur deux rangs quand c'est étroit.
fn tete(app: &App, large: bool) -> Element<'_, Message> {
    let d = &app.design;
    let nom = row![
        petit(d, "☰", app.config.volet, Some(Message::Volet)),
        text_input(t("Sans titre"), &app.nom)
            .on_input_maybe(app.lecture.is_none().then_some(Message::Nom))
            .on_submit(Message::NomValide)
            .size(18)
            .padding([4, 6])
            .style(d.champ()),
    ]
    .spacing(6)
    .align_y(Alignment::Center);
    let mut boutons = if app.note_convertible() {
        let format = if app.note.markdown { ".md" } else { ".txt" };
        row![petit(d, format, false, Some(Message::Format))]
    } else {
        // Un autre fichier garde son extension : son langage, pour mémoire.
        row![petit(d, app.langage().nom(), false, None)]
    }
    .spacing(4);
    if app.note.markdown {
        for (a, nom) in [
            (Affichage::Edition, t("Écrire")),
            (Affichage::Double, t("Les deux")),
            (Affichage::Lecture, t("Lire")),
        ] {
            let choisi = app.config.affichage == a;
            boutons = boutons.push(petit(d, nom, choisi, Some(Message::Affichage(a))));
        }
    }
    // Un gros fichier ne tient pas en mémoire : rien à copier d'un coup.
    if app.lecture.is_none() {
        let tout = Commande::CopierPartie(Copie::Document);
        boutons = boutons.push(petit(
            d,
            t("Copier tout"),
            false,
            Some(Message::Commande(tout)),
        ));
    }
    boutons = boutons.push(petit(d, t("Corbeille"), false, Some(Message::Corbeille)));
    // Panneaux des plugins (LYRA…), sinon la liste des plugins.
    let ouvert = app.config.panneau.as_deref();
    let mut panneaux = app.plugins.avec_panneau();
    if panneaux.is_empty() {
        panneaux.push((crate::plugins::GESTION.to_owned(), t("Plugins").to_owned()));
    }
    for (id, titre) in panneaux {
        let choisi = ouvert == Some(id.as_str());
        let m = Message::Panneau((!choisi).then_some(id));
        boutons = boutons.push(petit(d, titre, choisi, Some(m)));
    }
    if large {
        nom.push(boutons).into()
    } else {
        column![nom, boutons.wrap()].spacing(6).into()
    }
}

fn outils(app: &App) -> Element<'_, Message> {
    let d = &app.design;
    let h = &app.historique;
    let mut r = row![
        petit(
            d,
            t("Annuler"),
            false,
            h.peut_annuler().then_some(Message::Annuler)
        ),
        petit(
            d,
            t("Rétablir"),
            false,
            h.peut_retablir().then_some(Message::Retablir)
        ),
    ]
    .spacing(2);
    if app.note.markdown {
        for (nom, m) in [
            (t("Titre"), Message::Prefixer(Prefixe::Titre)),
            (t("Gras"), Message::Entourer("**")),
            (t("Italique"), Message::Entourer("*")),
            (t("Code"), Message::Entourer("`")),
            (t("Liste"), Message::Prefixer(Prefixe::Liste)),
            (t("Case"), Message::Prefixer(Prefixe::Case)),
            (t("Citation"), Message::Prefixer(Prefixe::Citation)),
            (t("Lien"), Message::InsererLien),
        ] {
            r = r.push(petit(d, nom, false, Some(m)));
        }
    }
    // Un format de données se lit toujours en chasse fixe.
    let structure = app.langage().structure();
    r.push(petit(
        d,
        t("Chasse fixe"),
        app.chasse_fixe(),
        (!structure).then_some(Message::ChasseFixe),
    ))
    .push(petit(
        d,
        t("Numéros"),
        app.config.numeros,
        Some(Message::Numeros),
    ))
    .push(petit(
        d,
        t("À la ligne"),
        app.config.retour,
        Some(Message::RetourLigne),
    ))
    .wrap()
    .into()
}

fn editeur(app: &App) -> Element<'_, Message> {
    let reglages = Reglages {
        langage: app.langage(),
        motif: app
            .recherche
            .as_ref()
            .map(|r| r.motif.clone())
            .unwrap_or_default(),
        courante: app
            .recherche
            .as_ref()
            .and_then(|r| r.trouvees.get(r.i).cloned()),
        couleurs: app.design.syntaxe,
    };
    editeur::TextEditor::new(&app.contenu)
        .id(EDITEUR)
        .placeholder(t("Écrivez ici…"))
        .on_action(Message::Edition)
        .on_menu(|p| Message::Commande(Commande::Menu(p)))
        .on_bloc(|g| Message::Commande(Commande::Bloc(g)))
        .bloc(app.bloc)
        .key_binding(touche)
        .font(if app.chasse_fixe() {
            Font::MONOSPACE
        } else {
            MINDLOG
        })
        .size(app.config.taille)
        .line_height(1.5)
        .padding([12, 16])
        .numeros(app.config.numeros)
        .wrapping(if app.config.retour {
            text::Wrapping::WordOrGlyph
        } else {
            text::Wrapping::None
        })
        .height(Fill)
        .style(app.design.editeur())
        .highlight_with::<Coloration>(reglages, coloration::format)
        .into()
}

/// Raccourcis propres à l'éditeur ; le reste garde son sens habituel.
fn touche(k: editeur::KeyPress) -> Option<Binding<Message>> {
    use keyboard::key::Named;
    if !matches!(k.status, editeur::Status::Focused { .. }) {
        return None;
    }
    let m = k.modifiers;
    // Sélection verticale au clavier (MLG-731).
    if m.alt() && m.shift() && !m.control() {
        let sens = match &k.key {
            keyboard::Key::Named(Named::ArrowUp) => Some(Sens::Haut),
            keyboard::Key::Named(Named::ArrowDown) => Some(Sens::Bas),
            keyboard::Key::Named(Named::ArrowLeft) => Some(Sens::Gauche),
            keyboard::Key::Named(Named::ArrowRight) => Some(Sens::Droite),
            _ => None,
        };
        if let Some(s) = sens {
            return Some(Binding::Custom(Message::Commande(Commande::BlocClavier(s))));
        }
    }
    if m.control() && !m.alt() {
        let cmd = |c| Some(Message::Commande(c));
        let message = match (k.key.to_latin(k.physical_key), m.shift()) {
            // Presse-papiers par l'application : la sélection verticale
            // aussi (MLG-728, MLG-731).
            (Some('c'), false) => cmd(Commande::Copier),
            // Tout le document : le raccourci de la fenêtre (MLG-741).
            (Some('c'), true) => return None,
            (Some('x'), false) => cmd(Commande::Couper),
            (Some('v'), false) => cmd(Commande::Coller),
            (Some('i'), true) => cmd(Commande::Reformater),
            (Some('z'), false) => Some(Message::Annuler),
            (Some('z'), true) | (Some('y'), false) => Some(Message::Retablir),
            (Some('b'), false) => Some(Message::Entourer("**")),
            (Some('i'), false) => Some(Message::Entourer("*")),
            (Some('e'), false) => Some(Message::Entourer("`")),
            (Some('k'), false) => Some(Message::InsererLien),
            _ => None,
        };
        if let Some(m) = message {
            return Some(Binding::Custom(m));
        }
    }
    let edition = |e| Some(Binding::Custom(Message::Edition(Action::Edit(e))));
    match &k.key {
        keyboard::Key::Named(Named::Tab) if m.shift() => edition(Edit::Unindent),
        keyboard::Key::Named(Named::Tab) if m.is_empty() => edition(Edit::Indent),
        keyboard::Key::Named(Named::Enter) if m.is_empty() => {
            Some(Binding::Custom(Message::Entree))
        }
        // Échap ferme la recherche, sans faire perdre le clavier.
        keyboard::Key::Named(Named::Escape) => None,
        _ => Binding::from_key_press(k),
    }
}

fn barre_recherche(app: &App) -> Element<'_, Message> {
    let d = &app.design;
    let Some(r) = &app.recherche else {
        return Space::new().into();
    };
    let n = r.trouvees.len();
    let pas = |m| (n > 0).then_some(m);
    container(
        row![
            text_input(t("Rechercher dans la note"), &r.motif)
                .id(CHAMP_NOTE)
                .on_input(Message::Motif)
                .on_submit(Message::Occurrence(true))
                .size(14)
                .padding([4, 6])
                .style(d.champ()),
            text(format!("{}/{n}", if n == 0 { 0 } else { r.i + 1 }))
                .size(13)
                .color(d.discret),
            petit(d, t("Précédent"), false, pas(Message::Occurrence(false))),
            petit(d, t("Suivant"), false, pas(Message::Occurrence(true))),
            petit(d, t("Fermer"), false, Some(Message::Echap)),
        ]
        .spacing(6)
        .align_y(Alignment::Center),
    )
    .padding([4, 6])
    .style(d.carte())
    .into()
}

fn bandeau<'a>(d: &Design, c: &Erreur) -> Element<'a, Message> {
    let disparu = *c == Erreur::Disparu;
    let (quoi, prendre) = if disparu {
        (
            t("Ce fichier n'est plus sur le disque."),
            t("Fermer la note"),
        )
    } else {
        (
            t("Ce fichier a changé sur le disque depuis son ouverture."),
            t("Prendre celle du disque"),
        )
    };
    let choix = |nom, c| petit(d, nom, false, Some(Message::Conflit(c)));
    container(
        column![
            text(quoi).size(14),
            row![
                choix(t("Garder ma version"), Conflit::Garder),
                choix(prendre, Conflit::Prendre),
                choix(t("Enregistrer une copie"), Conflit::Copie),
            ]
            .spacing(4)
            .wrap(),
        ]
        .spacing(4),
    )
    .padding([8, 12])
    .width(Fill)
    .style(d.bandeau())
    .into()
}

fn pied(app: &App) -> Element<'_, Message> {
    let d = &app.design;
    let etat = if let Some(i) = &app.info {
        i.clone()
    } else if let Some(l) = &app.lecture {
        lecture::statut(l)
    } else if app.note.modifiee && app.note.interne {
        t("Modifiée").into()
    } else if app.note.modifiee {
        t("Modifiée : Ctrl+S pour enregistrer").into()
    } else if app.note.chemin.is_some() {
        t("Enregistrée").into()
    } else {
        String::new()
    };
    // Zéro est singulier en français, pluriel en anglais.
    let un = |n: usize| n == 1 || (n == 0 && fr());
    let (m, c) = (app.compte.mots, app.compte.caracteres);
    let mots = if un(m) {
        tf("{} mot", &[&m])
    } else {
        tf("{} mots", &[&m])
    };
    let caracteres = if un(c) {
        tf("{} caractère", &[&c])
    } else {
        tf("{} caractères", &[&c])
    };
    let compte = match &app.lecture {
        Some(l) if l.edition.is_none() => lecture::pied(l),
        _ => format!("{mots}, {caracteres}"),
    };
    row![
        text(etat).size(12).color(d.discret),
        Space::new().width(Fill),
        text(compte).size(12).color(d.discret),
    ]
    .padding([0, 6])
    .into()
}

fn dialogue(app: &App) -> Element<'_, Message> {
    let d = &app.design;
    let nom = if app.nom.is_empty() {
        t("Sans titre")
    } else {
        &app.nom
    };
    let repondre = |nom, r| petit(d, nom, false, Some(Message::Repondre(r)));
    let boite = container(
        column![
            text(tf("Enregistrer les modifications de « {} » ?", &[&nom])).size(16),
            rule::horizontal(1),
            row![
                repondre(t("Revenir"), Reponse::Revenir),
                Space::new().width(Fill),
                repondre(t("Ne pas enregistrer"), Reponse::Abandonner),
                button(text(t("Enregistrer")).size(13))
                    .padding([5, 12])
                    .style(d.principal())
                    .on_press(Message::Repondre(Reponse::Enregistrer)),
            ]
            .spacing(6)
            .align_y(Alignment::Center),
        ]
        .spacing(14),
    )
    .padding(18)
    .max_width(460)
    .style(d.carte());
    container(boite)
        .center(Fill)
        .padding(20)
        .style(|_| container::Style {
            background: Some(iced::Color::from_rgba(0.0, 0.0, 0.0, 0.5).into()),
            ..Default::default()
        })
        .into()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn dates() {
        assert_eq!(date(0), (1970, 1, 1));
        assert_eq!(date(19_782), (2024, 2, 29));
        assert_eq!(date(20_803), (2026, 12, 16));
        let t0 = SystemTime::UNIX_EPOCH;
        assert_eq!(il_y_a(t0, t0 + Duration::from_secs(7200)), "il y a 2 h");
        // Une horloge en retard ne fait pas paniquer.
        assert_eq!(il_y_a(t0 + Duration::from_secs(9), t0), "à l'instant");
    }
}
