//! Dispositions des Réglages (MLG-616) : la navigation et les pages qui ne
//! sont pas un volet — accueil, catégorie, grille d'icônes, rail de la
//! recherche. La liste par groupes d'origine reste dans `panel.rs`.
//!
//! Toutes rangent les volets dans les neuf catégories de
//! `crate::settings_layout::CATEGORIES` ; un volet se montre comme dans la
//! liste (`plugins::view`), seuls l'accès et le retour changent.

use iced::widget::{Space, button, column, container, row, toggler, tooltip};
use iced::{Alignment, Border, Color, Element, Length};

use super::panel::{Panel, PanelMsg, Tab, Vue};
use super::{App, Msg, color, plugins};
use crate::i18n::text;
use crate::settings_layout::{CATEGORIES, Categorie, Disposition, categorie, categorie_de};

/// Volets retenus dans « Récents » (Accueil, Recherche d'abord).
pub const RECENTS_MAX: usize = 6;

/// Largeur d'une case de la grille d'icônes.
const CASE_W: f32 = 96.0;

impl App {
    /// La disposition choisie (`general.settings_layout`).
    pub(in crate::ui) fn disposition(&self) -> Disposition {
        Disposition::of(&self.cfg.general.settings_layout)
    }

    /// Ce que montre le tiroir à l'ouverture : le dernier volet pour la
    /// liste et les replis ; l'accueil de la disposition sinon.
    pub(in crate::ui) fn vue_initiale(&self) -> Vue {
        match self.disposition() {
            Disposition::Liste | Disposition::Replis => Vue::Volet,
            _ => Vue::Accueil,
        }
    }

    /// Volets montrés d'une catégorie : plugin actif, avancé seulement en
    /// configuration avancée (comme la liste, HIG PAT-13).
    pub(in crate::ui) fn volets_de(&self, c: &Categorie) -> Vec<&'static plugins::PluginInfo> {
        c.ids
            .iter()
            .filter_map(|id| plugins::BUILTIN.iter().find(|i| i.id == *id))
            .filter(|i| self.setting_visible(i.id))
            .collect()
    }

    /// Le dernier volet ouvert passe en tête des récents.
    pub(in crate::ui) fn retenir_recent(&mut self, tab: Tab) {
        self.reglages_recents.retain(|t| *t != tab);
        self.reglages_recents.insert(0, tab);
        self.reglages_recents.truncate(RECENTS_MAX);
    }

    /// Titre de l'en-tête quand le contenu n'est pas un volet.
    pub(in crate::ui) fn titre_vue(&self, p: &Panel) -> Option<&'static str> {
        match p.vue {
            Vue::Volet => None,
            Vue::Categorie(id) => categorie(id).map(|c| c.label),
            Vue::Accueil => Some(match self.disposition() {
                Disposition::Grille => "Tout afficher",
                Disposition::Recherche => "Recherche",
                Disposition::Niveaux => "Toutes les catégories",
                _ => "Accueil",
            }),
        }
    }

    /// Choix de la disposition, dans l'en-tête du tiroir : il se trouve
    /// quelle que soit la disposition.
    pub(in crate::ui) fn choix_disposition(&self) -> Element<'_, Msg> {
        self.choosable(
            iced::widget::pick_list(Disposition::ALL, Some(self.disposition()), |d| {
                Msg::Panel(PanelMsg::Disposition(d))
            })
            .font(self.font)
            .text_size(crate::ui::tokens::ts(12.0))
            .padding([4, 8]),
        )
    }

    /// Icône d'un volet ou d'une catégorie, au trait du texte voisin (HIG
    /// ICO-12).
    fn glyphe(&self, name: &'static str, size: f32, c: Color) -> Element<'static, Msg> {
        super::icons::get_weighted(name, iced::font::Weight::Medium)
            .map(|h| {
                iced::widget::svg(h)
                    .width(size)
                    .height(size)
                    .style(move |_, _| iced::widget::svg::Style { color: Some(c) })
                    .into()
            })
            .unwrap_or_else(|| Space::new().width(size).height(size).into())
    }

    /// Icône dans sa pastille teintée d'accent (One UI, Réglages de macOS).
    fn pastille(&self, name: &'static str, size: f32, vive: bool) -> Element<'static, Msg> {
        let accent = color(self.cfg.general.theme.accent, 1.0);
        let fg = self.ink().fg;
        container(self.glyphe(name, (size * 0.55).round(), fg))
            .width(size)
            .height(size)
            .center_x(size)
            .center_y(size)
            .style(move |_| container::Style {
                background: Some(
                    Color {
                        a: if vive { 0.55 } else { 0.22 },
                        ..accent
                    }
                    .into(),
                ),
                border: Border::default().rounded(size * 0.28),
                ..Default::default()
            })
            .into()
    }

    /// Style d'une ligne cliquable des pages : survol léger, choix teinté.
    fn style_ligne(
        &self,
        active: bool,
    ) -> impl Fn(&iced::Theme, button::Status) -> button::Style + use<> {
        let fg = self.ink().fg;
        let accent = color(self.cfg.general.theme.accent, 1.0);
        move |_, status| button::Style {
            background: if active {
                Some(Color { a: 0.16, ..accent }.into())
            } else if matches!(status, button::Status::Hovered | button::Status::Pressed) {
                Some(Color { a: 0.07, ..fg }.into())
            } else {
                None
            },
            text_color: fg,
            border: Border::default().rounded(11),
            ..Default::default()
        }
    }

    /// Entrée de navigation : icône, libellé, compte ou chevron.
    fn entree_nav(
        &self,
        icon: &'static str,
        label: &'static str,
        active: bool,
        fin: Option<String>,
        msg: Msg,
    ) -> Element<'_, Msg> {
        let ink = self.ink();
        let accent = color(self.cfg.general.theme.accent, 1.0);
        let mut content = row![
            self.glyphe(icon, 18.0, if active { accent } else { ink.fg }),
            text(crate::i18n::tr(label))
                .font(self.ui_font(iced::font::Weight::Medium))
                .size(crate::ui::tokens::ts(13.0))
                .width(Length::Fill),
        ]
        .spacing(10)
        .align_y(Alignment::Center);
        if let Some(f) = fin {
            content = content.push(
                text(f)
                    .font(self.font)
                    .size(crate::ui::tokens::ts(11.0))
                    .color(ink.dim),
            );
        }
        self.focusable(
            button(content)
                .width(Length::Fill)
                .padding([9, 12])
                .on_press(msg)
                .style(self.style_ligne(active)),
        )
    }

    /// Nombre de résultats de la recherche dans une catégorie.
    fn trouves_dans(c: &Categorie, found: &[&'static super::settings_search::Entry]) -> usize {
        found.iter().filter(|e| c.ids.contains(&e.page)).count()
    }

    /// A · Accueil et catégories : « Accueil », puis les neuf catégories.
    /// La catégorie du volet ouvert reste marquée.
    pub(in crate::ui) fn nav_accueil(
        &self,
        p: &Panel,
        found: &[&'static super::settings_search::Entry],
    ) -> Element<'_, Msg> {
        let searching = !p.search.trim().is_empty();
        let courante = match p.vue {
            Vue::Categorie(id) => Some(id),
            Vue::Volet => categorie_de(p.tab).map(|c| c.id),
            Vue::Accueil => None,
        };
        let mut nav = column![self.entree_nav(
            "emblem-system",
            "Accueil",
            p.vue == Vue::Accueil,
            None,
            Msg::Panel(PanelMsg::Vue(Vue::Accueil)),
        )]
        .spacing(2);
        for c in CATEGORIES {
            if self.volets_de(c).is_empty() {
                continue;
            }
            let n = Self::trouves_dans(c, found);
            if searching && n == 0 {
                continue;
            }
            nav = nav.push(self.entree_nav(
                c.icon,
                c.label,
                courante == Some(c.id),
                searching.then(|| n.to_string()),
                Msg::Panel(PanelMsg::Vue(Vue::Categorie(c.id))),
            ));
        }
        nav.into()
    }

    /// B · Catégories repliables : une seule ouverte, ses volets dessous,
    /// les onglets du volet ouvert sous lui. Recherche : les catégories qui
    /// ont une correspondance, ouvertes.
    pub(in crate::ui) fn nav_replis<'a>(
        &'a self,
        p: &'a Panel,
        found: &[&'static super::settings_search::Entry],
        entree: &dyn Fn(&'static str, &'static str, Tab) -> Element<'a, Msg>,
    ) -> Element<'a, Msg> {
        let searching = !p.search.trim().is_empty();
        let mut nav = column![].spacing(2);
        for c in CATEGORIES {
            let volets: Vec<_> = self
                .volets_de(c)
                .into_iter()
                .filter(|i| !searching || found.iter().any(|e| e.page == i.id))
                .collect();
            if volets.is_empty() {
                continue;
            }
            let ouverte = searching || p.ouverte == Some(c.id);
            let fin = format!("{}  {}", volets.len(), if ouverte { "▾" } else { "▸" });
            nav = nav.push(self.entree_nav(
                c.icon,
                c.label,
                p.vue == Vue::Categorie(c.id),
                Some(fin),
                Msg::Panel(PanelMsg::Replier(c.id)),
            ));
            if !ouverte {
                continue;
            }
            let mut sous = column![].spacing(2);
            for i in volets {
                sous = sous.push(entree(i.label, i.icon, i.id));
                if p.vue == Vue::Volet && p.tab == i.id {
                    sous = sous.push(self.nav_onglets(i.id));
                }
            }
            nav = nav.push(container(sous).padding(iced::Padding {
                left: 16.0,
                ..iced::Padding::ZERO
            }));
        }
        nav.into()
    }

    /// E · Rail d'icônes : la recherche (l'accueil), puis les catégories ;
    /// chacune nommée par sa bulle.
    pub(in crate::ui) fn nav_rail(
        &self,
        p: &Panel,
        found: &[&'static super::settings_search::Entry],
    ) -> Element<'_, Msg> {
        let ink = self.ink();
        let accent = color(self.cfg.general.theme.accent, 1.0);
        let searching = !p.search.trim().is_empty();
        let courante = match p.vue {
            Vue::Categorie(id) => Some(id),
            Vue::Volet => categorie_de(p.tab).map(|c| c.id),
            Vue::Accueil => None,
        };
        let case = |icon: &'static str, label: &'static str, active: bool, vue: Vue, n: usize| {
            let mut glyph = column![self.glyphe(icon, 20.0, if active { accent } else { ink.fg })]
                .align_x(Alignment::Center)
                .spacing(1);
            if searching && n > 0 {
                glyph = glyph.push(
                    text(n.to_string())
                        .font(self.font)
                        .size(crate::ui::tokens::ts(10.0))
                        .color(ink.dim),
                );
            }
            tooltip(
                self.focusable(
                    button(container(glyph).center_x(Length::Fill))
                        .width(44)
                        .padding([10, 0])
                        .on_press(Msg::Panel(PanelMsg::Vue(vue)))
                        .style(self.style_ligne(active)),
                ),
                text(crate::i18n::tr(label)).font(self.font),
                iced::widget::tooltip::Position::Right,
            )
        };
        let mut rail = column![case(
            "system-search",
            "Recherche",
            p.vue == Vue::Accueil,
            Vue::Accueil,
            0
        )]
        .spacing(4)
        .align_x(Alignment::Center);
        for c in CATEGORIES {
            if self.volets_de(c).is_empty() {
                continue;
            }
            rail = rail.push(case(
                c.icon,
                c.label,
                courante == Some(c.id),
                Vue::Categorie(c.id),
                Self::trouves_dans(c, found),
            ));
        }
        rail.into()
    }

    /// Onglets d'un volet en sous-entrées de la navigation (liste, replis).
    pub(in crate::ui) fn nav_onglets(&self, pkg: Tab) -> Element<'_, Msg> {
        let ink = self.ink();
        let accent = color(self.cfg.general.theme.accent, 1.0);
        let fg = ink.fg;
        let on = self.subtab(pkg);
        let mut col = column![].spacing(2);
        for (t, l) in plugins::visible_tabs(pkg, self.advanced()) {
            let active = t == on;
            let mut tab_label = row![
                text(crate::i18n::tr(l))
                    .font(if active { self.title_font() } else { self.font })
                    .size(crate::ui::tokens::ts(12.0))
                    .width(Length::Fill)
            ]
            .align_y(Alignment::Center);
            if plugins::is_advanced(pkg, Some(t)) {
                tab_label = tab_label.push(plugins::adv_icon(13.0));
            }
            col = col.push(
                self.focusable(
                    button(tab_label)
                        .width(Length::Fill)
                        .padding(iced::Padding {
                            top: 5.0,
                            bottom: 5.0,
                            left: 40.0,
                            right: 8.0,
                        })
                        .on_press(Msg::Panel(PanelMsg::SubTab(pkg, t)))
                        .style(move |_, status| button::Style {
                            // Onglet courant : le voile de sélection du
                            // paquet courant, en permanence (HIG LAY-07).
                            background: if active {
                                Some(Color { a: 0.16, ..accent }.into())
                            } else if matches!(
                                status,
                                button::Status::Hovered | button::Status::Pressed
                            ) {
                                Some(Color { a: 0.06, ..fg }.into())
                            } else {
                                None
                            },
                            // L'accent sur son propre fond teinté se lit mal :
                            // texte plein, comme le paquet choisi.
                            text_color: if active { ink.fg } else { ink.dim },
                            border: Border::default().rounded(8),
                            ..Default::default()
                        }),
                ),
            );
        }
        col.into()
    }

    /// Ligne d'un volet (One UI) : pastille, libellé, ce qu'il règle,
    /// chevron.
    fn ligne_volet(&self, info: &'static plugins::PluginInfo) -> Element<'_, Msg> {
        let ink = self.ink();
        self.focusable(
            button(
                row![
                    self.pastille(info.icon, 34.0, false),
                    column![
                        text(crate::i18n::tr(info.label))
                            .font(self.ui_font(iced::font::Weight::Medium))
                            .size(crate::ui::tokens::ts(13.0)),
                        text(crate::i18n::tr(info.summary))
                            .font(self.font)
                            .size(crate::ui::tokens::ts(12.0))
                            .color(ink.dim),
                    ]
                    .spacing(2)
                    .width(Length::Fill),
                    self.glyphe("go-next", 14.0, ink.dim),
                ]
                .spacing(12)
                .align_y(Alignment::Center),
            )
            .width(Length::Fill)
            .padding([8, 12])
            .on_press(Msg::Panel(PanelMsg::Tab(info.id)))
            .style(self.style_ligne(false)),
        )
    }

    /// Ligne d'une catégorie : pastille, libellé, ses volets en résumé.
    fn ligne_categorie(&self, c: &'static Categorie) -> Element<'_, Msg> {
        let ink = self.ink();
        let volets = self.volets_de(c);
        let mut noms: Vec<&str> = volets
            .iter()
            .take(4)
            .map(|i| crate::i18n::tr(i.label))
            .collect();
        if volets.len() > 4 {
            noms.push("…");
        }
        self.focusable(
            button(
                row![
                    self.pastille(c.icon, 34.0, false),
                    column![
                        text(crate::i18n::tr(c.label))
                            .font(self.ui_font(iced::font::Weight::Medium))
                            .size(crate::ui::tokens::ts(13.0)),
                        text(noms.join(", "))
                            .font(self.font)
                            .size(crate::ui::tokens::ts(12.0))
                            .color(ink.dim),
                    ]
                    .spacing(2)
                    .width(Length::Fill),
                    self.glyphe("go-next", 14.0, ink.dim),
                ]
                .spacing(12)
                .align_y(Alignment::Center),
            )
            .width(Length::Fill)
            .padding([8, 12])
            .on_press(Msg::Panel(PanelMsg::Vue(Vue::Categorie(c.id))))
            .style(self.style_ligne(false)),
        )
    }

    /// Bloc arrondi qui porte une liste de lignes.
    fn bloc<'a>(&self, contenu: Element<'a, Msg>) -> Element<'a, Msg> {
        let fg = self.ink().fg;
        container(contenu)
            .padding(4)
            .width(Length::Fill)
            .style(move |_| container::Style {
                background: Some(Color { a: 0.04, ..fg }.into()),
                border: Border::default()
                    .rounded(14)
                    .width(1)
                    .color(Color { a: 0.08, ..fg }),
                ..Default::default()
            })
            .into()
    }

    /// Lien de retour « ‹ … » au-dessus d'un volet ou d'une catégorie
    /// (dispositions sans navigation).
    fn retour(&self, label: &'static str, vue: Vue) -> Element<'_, Msg> {
        let accent = self.ink().accent;
        self.focusable(
            button(
                row![
                    self.glyphe("go-previous", 14.0, accent),
                    text(crate::i18n::tr(label))
                        .font(self.ui_font(iced::font::Weight::Medium))
                        .size(crate::ui::tokens::ts(13.0))
                        .color(accent),
                ]
                .spacing(6)
                .align_y(Alignment::Center),
            )
            .padding([4, 6])
            .style(button::text)
            .on_press(Msg::Panel(PanelMsg::Vue(vue))),
        )
    }

    /// Ce qui précède un volet : le chemin du retour, là où il n'y a pas de
    /// navigation pour s'y retrouver.
    pub(in crate::ui) fn avant_volet(&self, p: &Panel) -> Option<Element<'_, Msg>> {
        match self.disposition() {
            Disposition::Niveaux => {
                let c = categorie_de(p.tab)?;
                Some(self.retour(c.label, Vue::Categorie(c.id)))
            }
            Disposition::Grille => Some(self.retour("Tout afficher", Vue::Accueil)),
            _ => None,
        }
    }

    /// Page d'une catégorie : ses volets en lignes, chacun avec ce qu'il
    /// règle.
    pub(in crate::ui) fn page_categorie(&self, id: &'static str) -> Element<'_, Msg> {
        let Some(c) = categorie(id) else {
            return Space::new().into();
        };
        let mut col = column![].spacing(12);
        if self.disposition() == Disposition::Niveaux {
            col = col.push(self.retour("Toutes les catégories", Vue::Accueil));
        }
        let lignes = column(self.volets_de(c).into_iter().map(|i| self.ligne_volet(i))).spacing(2);
        col.push(self.bloc(lignes.into())).into()
    }

    /// Volets récents en pastilles ; rien s'il n'y en a pas encore.
    fn recents(&self) -> Option<Element<'_, Msg>> {
        let ink = self.ink();
        let volets: Vec<_> = self
            .reglages_recents
            .iter()
            .filter(|t| self.setting_visible(t))
            .filter_map(|t| plugins::BUILTIN.iter().find(|i| i.id == *t))
            .collect();
        if volets.is_empty() {
            return None;
        }
        let pastilles = row(volets.into_iter().map(|i| {
            self.focusable(
                button(
                    row![
                        self.glyphe(i.icon, 14.0, ink.fg),
                        text(crate::i18n::tr(i.label))
                            .font(self.font)
                            .size(crate::ui::tokens::ts(12.0)),
                    ]
                    .spacing(6)
                    .align_y(Alignment::Center),
                )
                .padding([6, 12])
                .on_press(Msg::Panel(PanelMsg::Tab(i.id)))
                .style(self.style_ligne(false)),
            )
        }))
        .spacing(8)
        .wrap();
        Some(
            column![self.section("Récents"), pastilles]
                .spacing(8)
                .into(),
        )
    }

    /// Interrupteur de la configuration avancée, en pied des pages des
    /// dispositions sans navigation (ailleurs, au pied de la navigation).
    fn interrupteur_avance(&self) -> Element<'_, Msg> {
        self.focusable(
            toggler(self.advanced())
                .text_size(12)
                .font(self.font)
                .label(crate::i18n::tr("Configuration avancée"))
                .on_toggle(|v| Msg::Panel(PanelMsg::Advanced(v))),
        )
    }

    /// Page d'accueil de la disposition.
    pub(in crate::ui) fn page_accueil(
        &self,
        p: &Panel,
        found: &[&'static super::settings_search::Entry],
    ) -> Element<'_, Msg> {
        match self.disposition() {
            Disposition::Grille => self.page_grille(p, found),
            Disposition::Niveaux => self.page_niveaux(),
            Disposition::Recherche => self.page_recherche(),
            _ => self.page_accueil_a(),
        }
    }

    /// A · Accueil : récents, puis les catégories en cartes sur deux
    /// colonnes.
    fn page_accueil_a(&self) -> Element<'_, Msg> {
        let ink = self.ink();
        let volets: usize = CATEGORIES.iter().map(|c| self.volets_de(c).len()).sum();
        let ecrans = self.monitors.len();
        // Tuiles d'état (Windows 11) : ce qui se lit sans ouvrir de volet ;
        // chacune mène au volet qui le règle.
        let tuile = |icon: &'static str, titre: &'static str, valeur: String, msg: Msg| {
            container(
                self.focusable(
                    button(
                        row![
                            self.pastille(icon, 34.0, true),
                            column![
                                text(crate::i18n::tr(titre))
                                    .font(self.font)
                                    .size(crate::ui::tokens::ts(11.0))
                                    .color(ink.dim),
                                text(valeur)
                                    .font(self.ui_font(iced::font::Weight::Medium))
                                    .size(crate::ui::tokens::ts(13.0)),
                            ]
                            .spacing(2),
                        ]
                        .spacing(10)
                        .align_y(Alignment::Center),
                    )
                    .width(Length::Fill)
                    .padding([10, 12])
                    .on_press(msg)
                    .style(self.style_ligne(false)),
                ),
            )
            .width(Length::FillPortion(1))
        };
        let tuiles = row![
            tuile(
                "video-display",
                "Écrans",
                crate::tr!("{n} branché(s)", n = ecrans),
                Msg::Panel(PanelMsg::Tab("screens")),
            ),
            tuile(
                "view-grid",
                "Volets affichés",
                volets.to_string(),
                Msg::Panel(PanelMsg::Vue(Vue::Accueil)),
            ),
            tuile(
                "hyprdesk-advanced",
                "Configuration avancée",
                crate::i18n::tr(if self.advanced() {
                    "Activée"
                } else {
                    "Désactivée"
                })
                .to_string(),
                Msg::Panel(PanelMsg::Advanced(!self.advanced())),
            ),
        ]
        .spacing(10);
        let mut col = column![tuiles].spacing(14);
        if let Some(r) = self.recents() {
            col = col.push(r);
        }
        col = col.push(self.section("Catégories"));
        let cats: Vec<_> = CATEGORIES
            .iter()
            .filter(|c| !self.volets_de(c).is_empty())
            .collect();
        let colonnes = if self.detail_width() >= 560.0 { 2 } else { 1 };
        for paire in cats.chunks(colonnes) {
            let mut ligne = row![].spacing(10);
            for c in paire {
                ligne = ligne.push(
                    container(self.bloc(self.ligne_categorie(c))).width(Length::FillPortion(1)),
                );
            }
            if paire.len() < colonnes {
                ligne = ligne.push(Space::new().width(Length::FillPortion(1)));
            }
            col = col.push(ligne);
        }
        col.into()
    }

    /// C · Trois niveaux, premier écran : les catégories en lignes.
    fn page_niveaux(&self) -> Element<'_, Msg> {
        let lignes = column(
            CATEGORIES
                .iter()
                .filter(|c| !self.volets_de(c).is_empty())
                .map(|c| self.ligne_categorie(c)),
        )
        .spacing(2);
        let mut col = column![].spacing(14);
        if let Some(r) = self.recents() {
            col = col.push(r);
        }
        col.push(self.bloc(lignes.into()))
            .push(self.interrupteur_avance())
            .into()
    }

    /// D · Grille d'icônes de tous les volets, par catégorie. Recherche :
    /// les volets qui correspondent s'allument, les autres s'effacent.
    fn page_grille(
        &self,
        p: &Panel,
        found: &[&'static super::settings_search::Entry],
    ) -> Element<'_, Msg> {
        let ink = self.ink();
        let accent = color(self.cfg.general.theme.accent, 1.0);
        let searching = !p.search.trim().is_empty();
        let mut col = column![].spacing(6);
        if searching {
            let n = CATEGORIES
                .iter()
                .flat_map(|c| self.volets_de(c))
                .filter(|i| found.iter().any(|e| e.page == i.id))
                .count();
            col = col.push(
                text(crate::tr!(
                    "{n} volet(s) pour « {q} » — Entrée ouvre le premier réglage trouvé.",
                    n = n,
                    q = p.search.trim().to_string()
                ))
                .font(self.font)
                .size(crate::ui::tokens::ts(12.0))
                .color(ink.dim),
            );
        }
        // Recherche : les catégories qui ont une correspondance d'abord, pour
        // que les volets allumés se voient sans défiler.
        let mut ordre: Vec<&'static Categorie> = CATEGORIES.iter().collect();
        if searching {
            ordre.sort_by_key(|c| Self::trouves_dans(c, found) == 0);
        }
        for c in ordre {
            let volets = self.volets_de(c);
            if volets.is_empty() {
                continue;
            }
            col = col.push(self.section(c.label));
            let cases = row(volets.into_iter().map(|i| {
                let hit = searching && found.iter().any(|e| e.page == i.id);
                let eteint = searching && !hit;
                self.focusable(
                    button(
                        column![
                            self.pastille(i.icon, 44.0, hit),
                            text(crate::i18n::tr(i.label))
                                .font(self.font)
                                .size(crate::ui::tokens::ts(12.0))
                                .color(if eteint { ink.dim } else { ink.fg })
                                .align_x(Alignment::Center)
                                .width(Length::Fill),
                        ]
                        .spacing(6)
                        .align_x(Alignment::Center),
                    )
                    .width(CASE_W)
                    .padding([8, 4])
                    .on_press(Msg::Panel(PanelMsg::Tab(i.id)))
                    .style(move |_, status| button::Style {
                        background: if hit {
                            Some(Color { a: 0.18, ..accent }.into())
                        } else if matches!(
                            status,
                            button::Status::Hovered | button::Status::Pressed
                        ) {
                            Some(Color { a: 0.07, ..ink.fg }.into())
                        } else {
                            None
                        },
                        text_color: ink.fg,
                        border: if hit {
                            Border::default()
                                .rounded(12)
                                .width(1)
                                .color(Color { a: 0.7, ..accent })
                        } else {
                            Border::default().rounded(12)
                        },
                        ..Default::default()
                    }),
                )
            }))
            .spacing(4)
            .wrap();
            col = col.push(cases);
        }
        col.push(Space::new().height(8))
            .push(self.interrupteur_avance())
            .into()
    }

    /// E · Recherche d'abord : l'invite, les récents, les catégories.
    fn page_recherche(&self) -> Element<'_, Msg> {
        let ink = self.ink();
        let total = super::settings_search::total(|id| self.setting_visible(id));
        let mut col = column![
            text(crate::tr!(
                "Tapez dans le champ « Rechercher un réglage… » : {n} réglages, trouvés par leur nom ou leur aide.",
                n = total
            ))
            .font(self.font)
            .size(crate::ui::tokens::ts(15.0))
            .color(ink.fg),
        ]
        .spacing(14);
        if let Some(r) = self.recents() {
            col = col.push(r);
        }
        col = col.push(self.section("Catégories"));
        let lignes = column(
            CATEGORIES
                .iter()
                .filter(|c| !self.volets_de(c).is_empty())
                .map(|c| self.ligne_categorie(c)),
        )
        .spacing(2);
        col.push(self.bloc(lignes.into())).into()
    }
}

#[cfg(test)]
mod tests {
    use crate::settings_layout::{CATEGORIES, categorie_de};
    use crate::ui::plugins::BUILTIN;

    /// Chaque paquet intégré est dans une catégorie, et une seule : sans
    /// quoi les dispositions par catégorie le perdraient (MLG-616).
    #[test]
    fn chaque_paquet_dans_une_categorie() {
        for p in BUILTIN {
            let n = CATEGORIES.iter().filter(|c| c.ids.contains(&p.id)).count();
            assert_eq!(n, 1, "{} dans {n} catégorie(s)", p.id);
        }
        for c in CATEGORIES {
            for id in c.ids {
                assert!(
                    BUILTIN.iter().any(|p| p.id == *id),
                    "{id} de {} n'est pas un paquet",
                    c.id
                );
            }
        }
        assert_eq!(categorie_de("bt").map(|c| c.id), Some("reseau"));
    }

    /// Icônes des catégories : chacune a son glyphe.
    #[test]
    fn icones_des_categories() {
        for c in CATEGORIES {
            assert!(super::super::icons::get(c.icon).is_some(), "{}", c.icon);
        }
    }
}
