//! L'apparence du dialogue de fichiers et du Coup d'œil hors du démon
//! (MLG-462) : le socle `hyprdesk-portal` les dessine lui-même, au thème du
//! démon. Tout vient de la configuration de l'utilisateur et du thème actif
//! du moteur (lu, jamais écrit) : couleurs, matière, polices du pack,
//! réglages d'accessibilité (mouvement et transparence réduits, contraste,
//! taille du texte) ; les icônes nommées sont résolues dans le thème
//! d'icônes choisi, le jeu de hyprdesk d'abord pour les symboliques.

use std::collections::HashMap;
use std::convert::Infallible;
use std::path::Path;

use iced::widget::{image, svg};
use iced::{Color, Element, Font};

use super::menu::{Line, Plume};
use super::quicklook::{Apparence, QlMsg};
use super::{icons, tokens};
use crate::config::Config;

/// Une icône résolue, prête à dessiner.
#[derive(Debug, Clone)]
pub enum Icône {
    /// Un SVG ; symbolique : teint à la couleur du texte.
    Vecteur(svg::Handle, bool),
    Image(image::Handle),
}

/// Thème, polices et icônes du socle.
pub struct ApparenceSocle {
    pub cfg: Config,
    famille: &'static str,
    police: Font,
    police_titre: Font,
    icônes: HashMap<String, Option<Icône>>,
}

impl ApparenceSocle {
    /// Le thème du démon : la configuration (réglages seuls, sans exécuter
    /// le reste de `settings.lua`), puis le thème actif du moteur et les
    /// réglages d'accessibilité posés aux jetons, comme le démon le fait.
    pub fn charger(config: &Path) -> Self {
        let cfg = crate::config::lua::load_settings_only(config).unwrap_or_default();
        let g = &cfg.general;
        tokens::set_user(
            g.reduced_transparency,
            g.reduced_motion,
            g.increase_contrast,
            g.text_scale,
        );
        match crate::theme_engine::bridge::active(&crate::theme_engine::paths::Roots::from_env()) {
            Some(a) => {
                tokens::set_palette(a.resolved.palette);
                tokens::set(a.resolved.design);
            }
            None => tokens::set_palette(crate::theme_engine::resolve::from_theme(&g.theme).palette),
        }
        Self::de_config(cfg)
    }

    /// Les polices d'une configuration, sur les jetons en place : la police
    /// choisie, sinon celle du pack, et leurs graisses (`App::body_font`,
    /// `App::title_font`).
    pub fn de_config(cfg: Config) -> Self {
        let typo = tokens::design().typography.clone();
        let famille = match cfg.general.font.as_ref().or(typo.family.as_ref()) {
            Some(f) => super::intern_font(f),
            None => crate::fonts::FAMILY,
        };
        let mut w = typo.weight;
        if crate::textrender::setting(&cfg.general.font_rendering).weight()
            == crate::textrender::Weight::Stronger
        {
            w = (w + 100).min(900);
        }
        let de = |weight| Font {
            family: iced::font::Family::Name(famille),
            weight,
            ..Font::DEFAULT
        };
        Self {
            police: de(tokens::weight(w)),
            police_titre: de(tokens::weight(typo.title_weight)),
            famille,
            cfg,
            icônes: HashMap::new(),
        }
    }

    /// Le thème iced des fenêtres (champs, listes), celui du démon.
    pub fn thème_iced(&self) -> iced::Theme {
        super::make_theme(&self.cfg)
    }

    /// Les noms qui restent à résoudre.
    pub fn manquantes<'n>(&self, noms: impl IntoIterator<Item = &'n str>) -> Vec<String> {
        noms.into_iter()
            .filter(|n| !self.icônes.contains_key(*n))
            .map(str::to_string)
            .collect()
    }

    /// Icônes résolues (`résoudre`), gardées.
    pub fn ajouter(&mut self, v: Vec<(String, Option<Icône>)>) {
        self.icônes.extend(v);
    }
}

/// Résout des icônes nommées (hors du fil de l'interface) : le glyphe de
/// hyprdesk pour une icône symbolique qu'il dessine, sinon le thème
/// d'icônes, Adwaita en repli.
pub fn résoudre(noms: Vec<String>, thème: Option<String>) -> Vec<(String, Option<Icône>)> {
    noms.into_iter()
        .map(|n| {
            let i = résoudre_un(&n, thème.as_deref());
            (n, i)
        })
        .collect()
}

fn résoudre_un(nom: &str, thème: Option<&str>) -> Option<Icône> {
    let bare = nom.strip_prefix(super::APP_ICON_KEY).unwrap_or(nom);
    if let Some(g) = super::builtin_glyph(nom) {
        return icons::get(g).map(|h| Icône::Vecteur(h, true));
    }
    let p = crate::launch::lookup_icon(bare, thème, 64)
        .or_else(|| crate::launch::lookup_icon(bare, Some("Adwaita"), 64))?;
    let symbolique = bare.ends_with("-symbolic") || icons::get(bare).is_some();
    if p.extension().is_some_and(|e| e == "svg" || e == "svgz") {
        Some(Icône::Vecteur(svg::Handle::from_path(p), symbolique))
    } else {
        Some(Icône::Image(image::Handle::from_path(p)))
    }
}

impl Apparence for ApparenceSocle {
    fn police(&self) -> Font {
        self.police
    }

    fn police_titre(&self) -> Font {
        self.police_titre
    }

    fn thème(&self) -> &crate::config::Theme {
        &self.cfg.general.theme
    }

    fn icône(
        &self,
        nom: &str,
        taille: f32,
        teinte: Color,
    ) -> Option<Element<'static, Infallible>> {
        match self.icônes.get(nom)?.as_ref()? {
            Icône::Vecteur(h, symbolique) => {
                let symbolique = *symbolique;
                Some(
                    svg(h.clone())
                        .width(taille)
                        .height(taille)
                        .style(move |_, _| svg::Style {
                            color: symbolique.then_some(teinte),
                        })
                        .into(),
                )
            }
            Icône::Image(h) => Some(image(h.clone()).width(taille).height(taille).into()),
        }
    }

    fn menu<'a>(
        &'a self,
        lignes: &[Line<QlMsg>],
        choisie: Option<usize>,
        alpha: f32,
    ) -> Element<'a, QlMsg> {
        let th = &self.cfg.general.theme;
        let ink = super::menu::Ink {
            fg: super::color(th.fg, 1.0),
            accent: super::color(th.accent, 1.0),
            alpha,
        };
        let plume = Plume {
            font: self.police,
            ui_family: self.famille,
            icônes: Box::new(move |n, s, t| self.icône(n, s, t)),
        };
        plume.menu_lines(ink, lignes, choisie, |m| m).into()
    }
}
