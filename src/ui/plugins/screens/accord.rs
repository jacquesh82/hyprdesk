//! Assistant « Alignement et couleurs automatiques » : une mire sur chacun, une photo des deux, et
//! l'écran voisin prend la bonne position et les couleurs de la référence.
//! Puis une retouche à l'œil, si besoin.
//!
//! Les surfaces appartiennent au bureau : le programme des Réglages lui passe
//! la main (`Command::ScreenMatch`). Calculs : `crate::accord`.

use std::path::PathBuf;
use std::sync::Arc;

use iced::widget::{Space, button, canvas, column, container, image, row, scrollable, stack};
use iced::{Alignment, Border, Color, Element, Length, Point, Size, Subscription, Task};

use super::super::super::{App, Msg as UiMsg, color};
use crate::accord::depot::{self, Evenement};
use crate::accord::{self as coeur, Axe, Mesure, Paire};
use crate::colors::Adjust;
use crate::i18n::tr;
use crate::screens::{Screen, Side};

#[derive(Debug, Clone)]
pub enum Msg {
    /// Ouvre l'assistant sur cette paire (référence, autre), ou demande laquelle.
    Ouvrir(Option<(String, String)>),
    Trouvees(Option<(String, String)>, Vec<Screen>),
    Fermer,
    /// Paire choisie à la première étape.
    Paire(usize),
    Depot(Evenement),
    /// Va à une étape.
    Etape(Etape),
    /// Photo déjà prise : la choisir sur le disque.
    Choisir,
    Choisie(Option<PathBuf>),
    Analysee(Result<Box<Mesure>, String>),
    /// Applique ce que dit la photo.
    Appliquer,
    /// Décale les repères de l'autre écran (px), sans encore le déplacer.
    Decaler(i32),
    /// Déplace l'autre écran du décalage réglé.
    Poser,
    Pose(i32, Result<Vec<Screen>, String>),
    Retoucher(Axe, bool, f32),
    /// Position et couleurs d'avant l'accord.
    Annuler,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Etape {
    /// Quels écrans accorder, quand plusieurs se touchent.
    Choix,
    /// QR de la page du téléphone.
    Telephone,
    /// Mires affichées, photo attendue.
    Mire,
    Analyse,
    Resultat(Box<Mesure>),
    /// Repères à faire coïncider d'un écran à l'autre.
    Position,
    /// Gris à comparer de part et d'autre du bord.
    Couleurs,
}

pub struct Accord {
    /// Paires possibles ; `paire` est celle qu'on accorde.
    paires: Vec<Paire>,
    paire: Paire,
    /// Surfaces : référence, autre. Vide pendant le choix d'un fichier.
    surfaces: Option<[iced::window::Id; 2]>,
    etape: Etape,
    mires: Option<[image::Handle; 2]>,
    jeton: String,
    adresse: Option<String>,
    qr: Option<image::Handle>,
    erreur: Option<String>,
    /// Décalage montré par les repères, pas encore appliqué.
    decalage: i32,
    /// Déplacement déjà appliqué depuis l'ouverture.
    deplace: i32,
    /// Couleurs à l'ouverture (référence, autre).
    couleurs: [Adjust; 2],
}

fn wrap(m: Msg) -> UiMsg {
    super::wrap(super::Msg::Accord(m))
}

fn poignee((w, h, px): crate::colors::Rgba) -> image::Handle {
    image::Handle::from_rgba(w, h, px)
}

fn analyser(
    photo: impl FnOnce() -> Result<Arc<Vec<u8>>, String> + Send + 'static,
    paire: Paire,
) -> Task<UiMsg> {
    Task::perform(
        async move {
            tokio::task::spawn_blocking(move || coeur::analyser(&photo()?, &paire).map(Box::new))
                .await
                .unwrap_or_else(|e| Err(e.to_string()))
        },
        |r| wrap(Msg::Analysee(r)),
    )
}

impl App {
    /// `screen-match [référence autre | off]`, depuis les Réglages ou la CLI.
    pub(in crate::ui) fn accord_command(&mut self, a: &str) -> Task<UiMsg> {
        let mots: Vec<&str> = a.split_whitespace().collect();
        self.accord_update(match mots.as_slice() {
            ["off"] => Msg::Fermer,
            [r, o] => Msg::Ouvrir(Some((r.to_string(), o.to_string()))),
            _ if self.accord.is_some() => Msg::Fermer,
            _ => Msg::Ouvrir(None),
        })
    }

    /// Page du téléphone : servie tant que l'accord est ouvert.
    pub(in crate::ui) fn accord_subscription(&self) -> Option<Subscription<UiMsg>> {
        let a = self.accord.as_ref()?;
        Some(Subscription::run_with(a.jeton.clone(), depot::flux).map(|e| wrap(Msg::Depot(e))))
    }

    pub(in crate::ui) fn accord_update(&mut self, m: Msg) -> Task<UiMsg> {
        match m {
            Msg::Ouvrir(paire) => {
                if self.fenetre {
                    return crate::ui::reglages::au_bureau(crate::control::Command::ScreenMatch(
                        paire.map_or(String::new(), |(r, o)| format!("{r} {o}")),
                    ));
                }
                let fin = self.accord_fermer();
                // Les positions du moment : l'accord part d'elles.
                let releve = Task::perform(
                    async {
                        tokio::task::spawn_blocking(crate::screens::detect)
                            .await
                            .ok()
                            .and_then(Result::ok)
                            .unwrap_or_default()
                    },
                    move |l| wrap(Msg::Trouvees(paire.clone(), l)),
                );
                return Task::batch([fin, releve]);
            }
            Msg::Trouvees(voulue, ecrans) => return self.accord_ouvrir(voulue, ecrans),
            Msg::Fermer => return self.accord_fermer(),
            _ => {}
        }
        let principal = self.cfg.general.primary.clone();
        let fichier = crate::screens::monitors_path(&self.config_path);
        let Some(a) = self.accord.as_mut() else {
            return Task::none();
        };
        match m {
            Msg::Ouvrir(_) | Msg::Trouvees(..) | Msg::Fermer => Task::none(),
            Msg::Paire(i) => {
                let Some(p) = a.paires.get(i).cloned() else {
                    return Task::none();
                };
                // L'autre écran n'est peut-être plus le même : ses surfaces
                // non plus.
                let fin = fermer_surfaces(a);
                a.paire = p;
                a.mires = None;
                a.etape = Etape::Telephone;
                let noms = [a.paire.reference.nom.clone(), a.paire.autre.nom.clone()];
                let couleurs = noms.map(|n| self.colors_of(&n));
                if let Some(a) = self.accord.as_mut() {
                    a.couleurs = couleurs;
                }
                fin.chain(self.accord_surfaces())
            }
            Msg::Depot(Evenement::Pret(adresse)) => {
                a.qr = crate::panorama::cast::qr_rgba(&adresse, 7).map(poignee);
                a.adresse = Some(adresse);
                Task::none()
            }
            Msg::Depot(Evenement::Impossible(e)) => {
                a.erreur = Some(e);
                Task::none()
            }
            Msg::Depot(Evenement::Ouvert) => {
                if a.etape == Etape::Telephone {
                    self.accord_etape(Etape::Mire)
                } else {
                    Task::none()
                }
            }
            Msg::Depot(Evenement::Photo(p)) => {
                if a.etape == Etape::Analyse {
                    return Task::none();
                }
                // Une photo ne vaut que pour les réglages de la mire.
                if a.etape != Etape::Mire {
                    a.erreur = Some(tr("affichez la mire avant de prendre la photo").to_string());
                    return Task::none();
                }
                a.erreur = None;
                a.etape = Etape::Analyse;
                analyser(move || Ok(p), a.paire.clone())
            }
            Msg::Etape(e) => self.accord_etape(e),
            Msg::Choisir => {
                // Le sélecteur s'ouvrirait sous les mires.
                let fin = fermer_surfaces(a);
                let titre = tr("Photo des deux mires").to_string();
                fin.chain(Task::perform(crate::portal::pick_image(titre, None), |p| {
                    wrap(Msg::Choisie(p))
                }))
            }
            Msg::Choisie(None) => self.accord_surfaces(),
            Msg::Choisie(Some(f)) => {
                a.erreur = None;
                a.etape = Etape::Analyse;
                let analyse = analyser(
                    move || {
                        let taille = std::fs::metadata(&f).map_err(|e| e.to_string())?.len();
                        if taille > coeur::PHOTO_MAX as u64 {
                            return Err(tr("photo trop lourde").to_string());
                        }
                        std::fs::read(&f).map(Arc::new).map_err(|e| e.to_string())
                    },
                    a.paire.clone(),
                );
                Task::batch([self.accord_surfaces(), analyse])
            }
            Msg::Analysee(r) => {
                if a.etape != Etape::Analyse {
                    return Task::none();
                }
                match r {
                    Ok(m) => {
                        tracing::info!(
                            "accord {} ↔ {} : {:.1} px (± {:.1}), repères à {:.2} px",
                            a.paire.reference.nom,
                            a.paire.autre.nom,
                            m.ecart,
                            m.variation / 2.0,
                            m.erreur
                        );
                        a.etape = Etape::Resultat(m);
                    }
                    Err(e) => {
                        a.erreur = Some(e);
                        a.etape = Etape::Mire;
                    }
                }
                Task::none()
            }
            Msg::Appliquer => {
                let Etape::Resultat(m) = &a.etape else {
                    return Task::none();
                };
                let m = m.clone();
                a.decalage = m.ecart.round() as i32;
                let (r, o) = (a.paire.reference.nom.clone(), a.paire.autre.nom.clone());
                let couleurs = match &m.couleurs {
                    Ok(c) if self.cfg.plugin_on("colors") && !self.gamma_tenue(&r, &o) => {
                        let (nr, no) = coeur::corriger(&self.colors_of(&r), &self.colors_of(&o), c);
                        self.colors_replace([(r, nr), (o, no)])
                    }
                    _ => Task::none(),
                };
                // Mêmes réglages qu'avant la mire si rien n'est corrigé.
                self.gamma_revenir();
                if let Some(a) = self.accord.as_mut() {
                    a.etape = Etape::Position;
                }
                Task::batch([couleurs, self.accord_update(Msg::Poser)])
            }
            Msg::Decaler(d) => {
                a.decalage += d;
                a.erreur = None;
                Task::none()
            }
            Msg::Poser => {
                let d = a.decalage;
                if d == 0 {
                    return Task::none();
                }
                let v = if a.paire.vertical() { (0, d) } else { (d, 0) };
                let nom = a.paire.autre.nom.clone();
                Task::perform(
                    async move {
                        tokio::task::spawn_blocking(move || {
                            coeur::deplacer(&nom, v, principal.as_deref(), &fichier)
                        })
                        .await
                        .unwrap_or_else(|e| Err(e.to_string()))
                    },
                    move |r| wrap(Msg::Pose(d, r)),
                )
            }
            Msg::Pose(d, Ok(l)) => {
                a.deplace += d;
                a.decalage -= d;
                a.erreur = None;
                let voulue = (a.paire.reference.nom.clone(), a.paire.autre.nom.clone());
                a.paire = coeur::paires(&l, principal.as_deref())
                    .into_iter()
                    .find(|p| (&p.reference.nom, &p.autre.nom) == (&voulue.0, &voulue.1))
                    .unwrap_or_else(|| a.paire.deplacee(d));
                a.mires = None;
                self.screens = l;
                Task::none()
            }
            Msg::Pose(_, Err(e)) => {
                a.erreur = Some(e);
                Task::none()
            }
            Msg::Retoucher(axe, moyens, d) => {
                let (r, o) = (a.paire.reference.nom.clone(), a.paire.autre.nom.clone());
                let (mut nr, mut no) = (self.colors_of(&r), self.colors_of(&o));
                coeur::retoucher(&mut nr, &mut no, axe, moyens, d);
                self.colors_replace([(r, nr), (o, no)])
            }
            Msg::Annuler => {
                let noms = [a.paire.reference.nom.clone(), a.paire.autre.nom.clone()];
                let [r, o] = a.couleurs.clone();
                a.decalage = -a.deplace;
                let [nr, no] = noms;
                let couleurs = self.colors_replace([(nr, r), (no, o)]);
                Task::batch([couleurs, self.accord_update(Msg::Poser)])
            }
        }
    }

    fn accord_ouvrir(
        &mut self,
        voulue: Option<(String, String)>,
        ecrans: Vec<Screen>,
    ) -> Task<UiMsg> {
        let mut paires = coeur::paires(&ecrans, self.cfg.general.primary.as_deref());
        if let Some((r, o)) = &voulue {
            // Dans un sens ou dans l'autre : la référence reste l'écran principal.
            paires.retain(|p| {
                let noms = (&p.reference.nom, &p.autre.nom);
                noms == (r, o) || noms == (o, r)
            });
        }
        let Some(paire) = paires.first().cloned() else {
            crate::hypr::notify(
                3,
                6000,
                tr("hyprdesk : il faut deux écrans actifs qui se touchent pour les accorder"),
            );
            return Task::none();
        };
        let couleurs = [
            self.colors_of(&paire.reference.nom),
            self.colors_of(&paire.autre.nom),
        ];
        self.accord = Some(Accord {
            etape: if paires.len() > 1 {
                Etape::Choix
            } else {
                Etape::Telephone
            },
            paires,
            paire,
            surfaces: None,
            mires: None,
            jeton: depot::jeton(),
            adresse: None,
            qr: None,
            erreur: None,
            decalage: 0,
            deplace: 0,
            couleurs,
        });
        self.accord_surfaces()
    }

    /// Pose une surface sur chacun des deux écrans.
    fn accord_surfaces(&mut self) -> Task<UiMsg> {
        use iced_layershell::reexport::{
            Anchor, KeyboardInteractivity, Layer, NewLayerShellSettings, OutputOption,
        };
        let Some(a) = self.accord.as_mut().filter(|a| a.surfaces.is_none()) else {
            return Task::none();
        };
        let ids = [iced::window::Id::unique(), iced::window::Id::unique()];
        a.surfaces = Some(ids);
        Task::batch(ids.into_iter().zip([false, true]).map(|(id, autre)| {
            Task::done(UiMsg::NewLayerShell {
                settings: NewLayerShellSettings {
                    size: Some((0, 0)),
                    layer: Layer::Overlay,
                    anchor: Anchor::Top | Anchor::Bottom | Anchor::Left | Anchor::Right,
                    exclusive_zone: Some(-1),
                    keyboard_interactivity: KeyboardInteractivity::None,
                    output_option: OutputOption::OutputName(a.paire.place(autre).nom.clone()),
                    namespace: Some("hyprdesk-accord".into()),
                    ..Default::default()
                },
                id,
            })
        }))
    }

    fn accord_etape(&mut self, e: Etape) -> Task<UiMsg> {
        let Some(a) = self.accord.as_mut() else {
            return Task::none();
        };
        a.erreur = None;
        a.etape = e;
        if a.etape != Etape::Mire {
            self.gamma_revenir();
            return Task::none();
        }
        if a.mires.is_none() {
            a.mires = a
                .paire
                .image(false)
                .zip(a.paire.image(true))
                .map(|(r, o)| [poignee(r), poignee(o)]);
        }
        // Pendant la photo, l'autre écran n'a que des gains et des gammas :
        // la correction mesurée se compose exactement avec eux.
        let nom = a.paire.autre.nom.clone();
        if self.cfg.plugin_on("colors") {
            let mut table = self.colors_map();
            let base = coeur::base(&self.colors_of(&nom));
            table.insert(nom, base);
            self.gamma.set(table);
        }
        Task::none()
    }

    /// La table gamma d'un de ces écrans est refusée : une correction
    /// enregistrée n'agirait pas, et se cumulerait à la suivante.
    fn gamma_tenue(&self, r: &str, o: &str) -> bool {
        let refus = self.gamma.status();
        crate::colors::session_sans_gamma().is_some()
            || [r, o].iter().any(|n| refus.contains_key(*n))
    }

    /// Rend les couleurs réglées, après la mire.
    fn gamma_revenir(&self) {
        if self.cfg.plugin_on("colors") {
            self.gamma.set(self.colors_map());
        }
    }

    fn accord_fermer(&mut self) -> Task<UiMsg> {
        let Some(mut a) = self.accord.take() else {
            return Task::none();
        };
        self.gamma_revenir();
        fermer_surfaces(&mut a)
    }

    /// Surface fermée par le compositeur (écran débranché) : l'accord s'arrête.
    pub(in crate::ui) fn accord_perdu(&mut self, id: iced::window::Id) -> Option<Task<UiMsg>> {
        self.accord
            .as_ref()
            .and_then(|a| a.surfaces)
            .is_some_and(|s| s.contains(&id))
            .then(|| self.accord_fermer())
    }

    /// Vue de la surface `id`, si c'en est une de l'accord.
    pub(in crate::ui) fn view_accord(&self, id: iced::window::Id) -> Option<Element<'_, UiMsg>> {
        let a = self.accord.as_ref()?;
        let autre = a.surfaces?.iter().position(|s| *s == id)? == 1;
        let fond: Element<'_, UiMsg> = match (&a.etape, &a.mires) {
            // La mire reste pendant l'analyse : une photo ratée se refait aussitôt.
            (Etape::Mire | Etape::Analyse, Some(m)) => image(m[usize::from(autre)].clone())
                .width(Length::Fill)
                .height(Length::Fill)
                .content_fit(iced::ContentFit::Fill)
                .into(),
            (etape, _) => canvas(Reperes {
                paire: a.paire.deplacee(a.decalage),
                autre,
                dessin: match etape {
                    Etape::Position => Dessin::Lignes,
                    Etape::Couleurs => Dessin::Gris,
                    _ => Dessin::Rien,
                },
            })
            .width(Length::Fill)
            .height(Length::Fill)
            .into(),
        };
        if autre {
            return Some(fond);
        }
        let (x, y, w, h) = a.paire.libre();
        let carte = container(self.accord_carte(a))
            .center(Length::Fill)
            .padding(16);
        Some(
            stack![
                fond,
                container(container(carte).width(w as f32).height(h as f32)).padding(
                    iced::Padding {
                        left: x as f32,
                        top: y as f32,
                        ..iced::Padding::ZERO
                    }
                ),
            ]
            .into(),
        )
    }

    /// Carte des commandes, sur la référence, hors de la mire.
    fn accord_carte<'a>(&'a self, a: &'a Accord) -> Element<'a, UiMsg> {
        let th = &self.cfg.general.theme;
        let (fg, accent, bg) = (color(th.fg, 1.0), color(th.accent, 1.0), color(th.bg, 0.96));
        let ligne = |s: String| {
            iced::widget::text(s)
                .font(self.font)
                .size(crate::ui::tokens::ts(15.0))
                .color(fg)
        };
        let bouton = |s: &'static str, m: Msg, principal: bool| -> Element<'a, UiMsg> {
            button(ligne(tr(s).to_string()).color(if principal { color(th.bg, 1.0) } else { fg }))
                .padding([7, 14])
                .style(if principal {
                    button::primary
                } else {
                    button::secondary
                })
                .on_press(wrap(m))
                .into()
        };
        let (r, o) = (&a.paire.reference.nom, &a.paire.autre.nom);
        // Où l'on en est, sur quatre étapes.
        let rang = match a.etape {
            Etape::Choix => 0,
            Etape::Telephone => 1,
            Etape::Mire | Etape::Analyse => 2,
            Etape::Resultat(_) | Etape::Position | Etape::Couleurs => 3,
        };
        let etapes = ["Écrans", "Téléphone", "Photo", "Réglage"]
            .into_iter()
            .enumerate()
            .map(|(i, nom)| {
                ligne(format!("{} · {}", i + 1, tr(nom)))
                    .size(crate::ui::tokens::ts(12.0))
                    .color(if i == rang {
                        accent
                    } else {
                        Color { a: 0.55, ..fg }
                    })
                    .into()
            });
        let titre = if a.etape == Etape::Choix {
            tr("Alignement et couleurs automatiques").to_string()
        } else {
            crate::tr!("Accorder {o} à {r}", o = o, r = r)
        };
        let mut col = column![
            row(etapes).spacing(18),
            iced::widget::text(titre)
                .font(self.title_font())
                .size(crate::ui::tokens::ts(22.0))
                .color(accent),
        ]
        .spacing(12);
        let mut actions: Vec<Element<'a, UiMsg>> = Vec::new();
        match &a.etape {
            Etape::Choix => {
                col = col.push(ligne(
                    tr("Une photo des deux écrans, prise avec le téléphone, donne leur décalage et leur écart de couleur ; l'assistant les corrige. Lesquels accorder ?")
                        .to_string(),
                ));
                for (i, p) in a.paires.iter().enumerate() {
                    col = col.push(
                        button(ligne(format!("{} ↔ {}", p.reference.nom, p.autre.nom)))
                            .padding([8, 16])
                            .style(button::secondary)
                            .on_press(wrap(Msg::Paire(i))),
                    );
                }
            }
            Etape::Telephone => {
                col = col.push(ligne(
                    tr("Visez ce code avec l'appareil photo du téléphone, sur le même réseau : la mire s'affiche sur les deux écrans, et la page qui s'ouvre prend la photo et l'envoie ici.")
                        .to_string(),
                ));
                if let Some(q) = &a.qr {
                    col = col.push(
                        container(image(q.clone()).width(230).height(230))
                            .width(Length::Fill)
                            .align_x(Alignment::Center),
                    );
                }
                if let Some(u) = &a.adresse {
                    let court = u.split("/?").next().unwrap_or(u).to_string();
                    col = col.push(ligne(court).size(crate::ui::tokens::ts(12.0)));
                }
                actions.push(bouton("Sans téléphone", Msg::Etape(Etape::Mire), false));
                actions.push(bouton("Régler à l'œil", Msg::Etape(Etape::Position), false));
            }
            Etape::Mire => {
                col = col.push(ligne(
                    tr("Photographiez les deux mires ensemble, de là où vous travaillez : les huit codes entiers, sans reflet.")
                        .to_string(),
                ));
                actions.push(bouton("Choisir une photo…", Msg::Choisir, false));
                if a.qr.is_some() {
                    actions.push(bouton(
                        "Code du téléphone",
                        Msg::Etape(Etape::Telephone),
                        false,
                    ));
                }
                actions.push(bouton("Régler à l'œil", Msg::Etape(Etape::Position), false));
            }
            Etape::Analyse => {
                col = col.push(ligne(tr("Analyse de la photo…").to_string()));
            }
            Etape::Resultat(m) => {
                let d = m.ecart.round() as i32;
                col = col.push(ligne(if d == 0 {
                    crate::tr!("{o} est déjà bien placé.", o = o)
                } else {
                    let sens = match (a.paire.vertical(), d > 0) {
                        (true, true) => tr("plus bas"),
                        (true, false) => tr("plus haut"),
                        (false, true) => tr("plus à droite"),
                        (false, false) => tr("plus à gauche"),
                    };
                    crate::tr!(
                        "Position : {o} est en réalité {d} px {sens} que sa place dans la disposition.",
                        o = o,
                        d = d.abs(),
                        sens = sens
                    )
                }));
                if m.variation > 16.0 {
                    col = col.push(
                        ligne(crate::tr!(
                            "Le décalage varie de {v} px le long du bord : les deux dalles n'ont pas la même densité ou ne sont pas dans le même plan. Il sera juste au milieu.",
                            v = m.variation.round() as i32
                        ))
                        .size(crate::ui::tokens::ts(12.0)),
                    );
                }
                col = col.push(ligne(match &m.couleurs {
                    Err(e) => crate::tr!("Couleurs : {e}", e = e),
                    Ok(_) if !self.cfg.plugin_on("colors") => tr(
                        "Couleurs : le paquet « Couleurs des écrans » est coupé, elles ne changeront pas.",
                    )
                    .to_string(),
                    Ok(_) if self.gamma_tenue(r, o) => tr(
                        "Couleurs : mesurées, mais elles ne peuvent pas changer ici.",
                    )
                    .to_string(),
                    Ok(c) => {
                        let (nr, no) = coeur::corriger(&self.colors_of(r), &self.colors_of(o), c);
                        let pc = |x: f32| (x * 100.0).round() as i32;
                        let mut t = crate::tr!(
                            "Couleurs de {o} : rouge {r} %, vert {v} %, bleu {b} %, gamma {g}.",
                            o = o,
                            r = pc(no.red),
                            v = pc(no.green),
                            b = pc(no.blue),
                            g = format!("{:.2}", no.gamma)
                        );
                        if nr != self.colors_of(r) {
                            t.push(' ');
                            let max = |a: &Adjust| a.red.max(a.green).max(a.blue);
                            t += &crate::tr!(
                                "{r} baisse à {n} % : {o} ne peut pas être plus lumineux.",
                                r = r,
                                o = o,
                                n = pc(max(&nr) / max(&self.colors_of(r)))
                            );
                        }
                        t
                    }
                }));
                actions.push(bouton("Appliquer", Msg::Appliquer, true));
                actions.push(bouton("Refaire la photo", Msg::Etape(Etape::Mire), false));
            }
            Etape::Position => {
                let (moins, plus) = if a.paire.vertical() {
                    ("↑", "↓")
                } else {
                    ("←", "→")
                };
                let pas = |s: String, d: i32| -> Element<'a, UiMsg> {
                    button(ligne(s))
                        .padding([6, 12])
                        .style(button::secondary)
                        .on_press(wrap(Msg::Decaler(d)))
                        .into()
                };
                col = col.push(ligne(
                    tr("Chaque ligne doit continuer d'un écran à l'autre, au même numéro. Décalez jusqu'à ce qu'elles se suivent.")
                        .to_string(),
                ));
                col = col.push(
                    row![
                        pas(format!("{moins} 10"), -10),
                        pas(format!("{moins} 1"), -1),
                        ligne(if a.decalage == 0 {
                            "0 px".into()
                        } else {
                            format!("{:+} px", a.decalage)
                        })
                        .width(84)
                        .align_x(Alignment::Center),
                        pas(format!("1 {plus}"), 1),
                        pas(format!("10 {plus}"), 10),
                    ]
                    .spacing(6)
                    .align_y(Alignment::Center),
                );
                if a.decalage != 0 {
                    actions.push(bouton("Garder cette position", Msg::Poser, true));
                }
                actions.push(bouton(
                    "Couleurs",
                    Msg::Etape(Etape::Couleurs),
                    a.decalage == 0,
                ));
                actions.push(bouton("Refaire la photo", Msg::Etape(Etape::Mire), false));
            }
            Etape::Couleurs => {
                col = col.push(ligne(crate::tr!(
                    "Chaque gris doit être le même des deux côtés du bord. Les boutons changent {o}.",
                    o = o
                )));
                if !self.cfg.plugin_on("colors") {
                    col = col.push(ligne(
                        tr("Le paquet « Couleurs des écrans » est coupé : rien ne changera.")
                            .to_string(),
                    ));
                }
                let libre = self.cfg.plugin_on("colors") && !self.gamma_tenue(r, o);
                for (titre, moyens) in [("Gris clair", false), ("Gris moyen et foncé", true)] {
                    let mut l = column![ligne(tr(titre).to_string()).color(accent)].spacing(5);
                    for (axe, moins, plus) in [
                        (Axe::Clarte, "Plus sombre", "Plus clair"),
                        (Axe::Chaleur, "Plus froid", "Plus chaud"),
                        (Axe::Teinte, "Plus rose", "Plus vert"),
                    ] {
                        let b = |s: &'static str, d: f32| {
                            button(ligne(tr(s).to_string()).center().width(Length::Fill))
                                .width(150)
                                .padding([5, 10])
                                .style(button::secondary)
                                .on_press_maybe(libre.then(|| wrap(Msg::Retoucher(axe, moyens, d))))
                        };
                        l = l.push(row![b(moins, -0.01), b(plus, 0.01)].spacing(6));
                    }
                    col = col.push(l);
                }
                actions.push(bouton("Position", Msg::Etape(Etape::Position), false));
                actions.push(bouton("Refaire la photo", Msg::Etape(Etape::Mire), false));
            }
        }
        let gamma = self.gamma.status();
        // Une cause commune se dit une fois, pas une par écran.
        let session = crate::colors::session_sans_gamma();
        let commune = session.is_some();
        let refus = [r, o].into_iter().filter(|_| !commune).filter_map(|n| {
            gamma
                .get(n.as_str())
                .map(|e| crate::tr!("{m} : {e}", m = n, e = e))
        });
        for e in a.erreur.clone().into_iter().chain(session).chain(refus) {
            col = col.push(ligne(e).color(crate::ui::tone::warning()));
        }
        if a.deplace != 0 || [self.colors_of(r), self.colors_of(o)] != a.couleurs {
            actions.push(bouton("Revenir à avant", Msg::Annuler, false));
        }
        if !actions.is_empty() {
            actions.push(Space::new().width(4).into());
        }
        actions.push(bouton(
            if matches!(a.etape, Etape::Position | Etape::Couleurs) {
                "Terminer"
            } else {
                "Fermer"
            },
            Msg::Fermer,
            false,
        ));
        col = col.push(row(actions).spacing(8).align_y(Alignment::Center).wrap());
        container(scrollable(container(col).padding(20)))
            .max_width(560)
            .style(move |_| container::Style {
                background: Some(bg.into()),
                border: Border::default()
                    .rounded(16)
                    .width(1)
                    .color(Color { a: 0.4, ..accent }),
                ..Default::default()
            })
            .into()
    }
}

fn fermer_surfaces(a: &mut Accord) -> Task<UiMsg> {
    Task::batch(
        a.surfaces
            .take()
            .into_iter()
            .flatten()
            .map(iced::window::close),
    )
}

#[derive(Clone, Copy, PartialEq)]
enum Dessin {
    Rien,
    Lignes,
    Gris,
}

/// Repères de la retouche à l'œil, aux mêmes coordonnées sur les deux écrans.
struct Reperes {
    paire: Paire,
    autre: bool,
    dessin: Dessin,
}

impl canvas::Program<UiMsg> for Reperes {
    type State = ();

    fn draw(
        &self,
        _: &(),
        renderer: &iced::Renderer,
        _: &iced::Theme,
        bounds: iced::Rectangle,
        _: iced::mouse::Cursor,
    ) -> Vec<canvas::Geometry> {
        let mut f = canvas::Frame::new(renderer, bounds.size());
        let (w, h) = (bounds.width, bounds.height);
        f.fill_rectangle(Point::ORIGIN, bounds.size(), Color::from_rgb8(26, 26, 28));
        let vertical = self.paire.vertical();
        let e = self.paire.place(self.autre);
        // Début de l'écran le long du bord, sa longueur, sa profondeur.
        let (debut, longueur, profondeur) = if vertical { (e.y, h, w) } else { (e.x, w, h) };
        // Bande en travers de l'écran, à `v` px (global) du début.
        let bande = |f: &mut canvas::Frame, v: f32, ep: f32, c: Color| {
            let v = v - debut as f32;
            let (p, t) = if vertical {
                (Point::new(0.0, v), Size::new(profondeur, ep))
            } else {
                (Point::new(v, 0.0), Size::new(ep, profondeur))
            };
            f.fill_rectangle(p, t, c);
        };
        match self.dessin {
            Dessin::Rien => {}
            Dessin::Gris => {
                let (a, b) = self.paire.commun();
                let pas = (b - a) as f32 / 4.0;
                for (i, g) in [235u8, 150, 80, 32].into_iter().enumerate() {
                    bande(
                        &mut f,
                        a as f32 + pas * i as f32,
                        pas,
                        Color::from_rgb8(g, g, g),
                    );
                }
            }
            Dessin::Lignes => {
                const COULEURS: [[u8; 3]; 4] = [
                    [255, 196, 64],
                    [96, 208, 255],
                    [255, 128, 160],
                    [128, 232, 128],
                ];
                let premiere = debut.div_euclid(50);
                for n in premiere..=premiere + (longueur / 50.0) as i32 + 1 {
                    let v = (n * 50) as f32;
                    let entiere = n.rem_euclid(2) == 0;
                    let [r, g, b] = COULEURS[n.div_euclid(2).rem_euclid(4) as usize];
                    let c = Color {
                        a: if entiere { 1.0 } else { 0.35 },
                        ..Color::from_rgb8(r, g, b)
                    };
                    let ep = if entiere { 2.0 } else { 1.0 };
                    bande(&mut f, v, ep, c);
                    if !entiere {
                        continue;
                    }
                    // Numéro, tout contre le bord commun.
                    let l = v - debut as f32;
                    let (p, ax) = match self.paire.bord(self.autre) {
                        Side::Right => (Point::new(w - 10.0, l + 4.0), Alignment::End),
                        Side::Left => (Point::new(10.0, l + 4.0), Alignment::Start),
                        Side::Above => (Point::new(l + 6.0, 8.0), Alignment::Start),
                        Side::Below => (Point::new(l + 6.0, h - 28.0), Alignment::Start),
                    };
                    f.fill_text(canvas::Text {
                        content: (n / 2).to_string(),
                        position: p,
                        color: c,
                        size: iced::Pixels(17.0),
                        align_x: ax.into(),
                        ..Default::default()
                    });
                }
            }
        }
        vec![f.into_geometry()]
    }
}
