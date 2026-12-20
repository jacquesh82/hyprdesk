//! Profils de fenêtres (MLG-631) : Hyprland, Windows 11, macOS.
//!
//! Le **profil** (`window_profile`) dit dans quel mode s'ouvre un workspace :
//! en mosaïque (Hyprland), ou en plein bureau, fenêtres flottantes (Windows 11,
//! macOS). Le **style du plein bureau** dit comment les fenêtres s'y
//! comportent : ce qui donne le focus, ce que devient le premier clic, les
//! barres de titre, les bords qu'on tire. Un workspace en mosaïque n'est
//! jamais touché.
//!
//! Sous le profil Hyprland, le style d'un plein bureau se choisit
//! (`full_desktop_style`, Windows 11 par défaut) ; « Mes réglages »
//! (`custom`) reprend les clés `focus` et `hyprbars`, telles qu'elles étaient
//! avant les profils. Sous un autre profil, le style est le sien.
//!
//! Un style est un jeu de préréglages que l'on retouche : les retouches sont
//! gardées par style (`desktop_styles`), et « Rétablir » rend les préréglages.
//! Une clé `focus` ou `hyprbars` écrite dans hyprdesk.lua garde le dernier
//! mot, quel que soit le style.

use crate::config::{Config, DesktopFocus, FocusMode, FocusOnClose};
use crate::settings::Settings;

/// Profil de fenêtres (`window_profile`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Profile {
    /// Mosaïque ; le plein bureau à la demande.
    #[default]
    Hyprland,
    /// Plein bureau d'office, à la manière de Windows 11.
    Windows,
    /// Plein bureau d'office, à la manière de macOS.
    Macos,
}

impl Profile {
    pub const ALL: [Profile; 3] = [Profile::Hyprland, Profile::Windows, Profile::Macos];

    pub fn as_str(self) -> &'static str {
        match self {
            Profile::Hyprland => "hyprland",
            Profile::Windows => "windows",
            Profile::Macos => "macos",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        Some(match s {
            "hyprland" => Profile::Hyprland,
            "windows" | "windows11" => Profile::Windows,
            "macos" | "mac" => Profile::Macos,
            _ => return None,
        })
    }

    /// Nom affiché (noms propres, non traduits).
    pub fn label(self) -> &'static str {
        match self {
            Profile::Hyprland => "Hyprland",
            Profile::Windows => "Windows 11",
            Profile::Macos => "macOS",
        }
    }

    /// Un workspace sans mode mémorisé s'ouvre en plein bureau.
    pub fn full_desktop(self) -> bool {
        self != Profile::Hyprland
    }
}

/// Style du plein bureau (`full_desktop_style` sous le profil Hyprland).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Style {
    #[default]
    Windows,
    Macos,
    /// « Mes réglages » : les clés `focus` et `hyprbars`.
    Custom,
}

impl Style {
    pub const ALL: [Style; 3] = [Style::Windows, Style::Macos, Style::Custom];

    pub fn as_str(self) -> &'static str {
        match self {
            Style::Windows => "windows",
            Style::Macos => "macos",
            Style::Custom => "custom",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        Some(match s {
            "windows" | "windows11" => Style::Windows,
            "macos" | "mac" => Style::Macos,
            "custom" => Style::Custom,
            _ => return None,
        })
    }

    /// Nom affiché, en français : traduit à l'affichage.
    pub fn label(self) -> &'static str {
        match self {
            Style::Windows => "Windows 11",
            Style::Macos => "macOS",
            Style::Custom => "Mes réglages",
        }
    }

    /// Préréglages du style ; « Mes réglages » n'en a pas.
    pub fn preset(self) -> Prefs {
        let focus = |swallow_click| DesktopFocus {
            mode: FocusMode::Click,
            threshold: 0,
            swallow_click,
            // Un lien cliqué dans une application amène le navigateur devant.
            on_activate: true,
            on_close: FocusOnClose::Recent,
        };
        match self {
            // Le clic qui met une fenêtre devant agit aussi dans la fenêtre.
            Style::Windows => Prefs {
                focus: focus(false),
                bars: true,
                edges: true,
            },
            // Le premier clic ne fait qu'activer la fenêtre.
            Style::Macos => Prefs {
                focus: focus(true),
                bars: true,
                edges: true,
            },
            Style::Custom => Prefs {
                focus: DesktopFocus::default(),
                bars: false,
                edges: false,
            },
        }
    }
}

/// Ce qu'un style pose tant qu'un écran est en plein bureau.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Prefs {
    /// Ce qui donne le focus, et ce qui l'entoure.
    pub focus: DesktopFocus,
    /// Barres de titre Hyprbars.
    pub bars: bool,
    /// Bords à la manière d'un bureau : tirés à la souris pour redimensionner,
    /// curseur qui change dessus, fenêtres flottantes aimantées.
    pub edges: bool,
}

/// Réglages de chaque style, retouches comprises (`desktop_styles`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Styles {
    pub windows: Prefs,
    pub macos: Prefs,
}

impl Default for Styles {
    fn default() -> Self {
        Self {
            windows: Style::Windows.preset(),
            macos: Style::Macos.preset(),
        }
    }
}

impl Styles {
    /// Les réglages d'un style ; aucun pour « Mes réglages ».
    pub fn get(&self, s: Style) -> Option<&Prefs> {
        match s {
            Style::Windows => Some(&self.windows),
            Style::Macos => Some(&self.macos),
            Style::Custom => None,
        }
    }

    pub fn get_mut(&mut self, s: Style) -> Option<&mut Prefs> {
        match s {
            Style::Windows => Some(&mut self.windows),
            Style::Macos => Some(&mut self.macos),
            Style::Custom => None,
        }
    }
}

/// Style du plein bureau pour un profil et le choix fait sous Hyprland.
pub fn style_of(profile: Profile, chosen: Style) -> Style {
    match profile {
        Profile::Hyprland => chosen,
        Profile::Windows => Style::Windows,
        Profile::Macos => Style::Macos,
    }
}

/// Style du plein bureau en vigueur.
pub fn style(c: &Config) -> Style {
    style_of(c.general.window_profile, c.general.full_desktop_style)
}

/// Réglages en vigueur en plein bureau.
pub fn prefs(c: &Config) -> Prefs {
    let g = &c.general;
    let mine = Prefs {
        focus: g.desktop_focus,
        bars: g.hyprbars,
        edges: false,
    };
    let Some(p) = g.desktop_styles.get(style(c)) else {
        return mine;
    };
    // hyprdesk.lua garde le dernier mot.
    Prefs {
        focus: if c.keys_user.contains("focus") {
            mine.focus
        } else {
            p.focus
        },
        bars: if c.keys_user.contains("hyprbars") {
            mine.bars
        } else {
            p.bars
        },
        edges: p.edges,
    }
}

/// Style que les réglages `s` mettent en vigueur (ce qu'ils ne disent pas
/// vient de `c`).
fn edited_style(s: &Settings, c: &Config) -> Style {
    style_of(
        s.window_profile.unwrap_or(c.general.window_profile),
        s.full_desktop_style.unwrap_or(c.general.full_desktop_style),
    )
}

/// Retouche le style en vigueur ; faux sous « Mes réglages », où les clés
/// `focus` et `hyprbars` portent elles-mêmes les valeurs.
fn edit(s: &mut Settings, c: &Config, f: impl FnOnce(&mut Prefs)) -> bool {
    let style = edited_style(s, c);
    let mut all = s.desktop_styles.unwrap_or(c.general.desktop_styles);
    let Some(p) = all.get_mut(style) else {
        return false;
    };
    f(p);
    s.desktop_styles = (all != Styles::default()).then_some(all);
    true
}

/// Change le focus du plein bureau : celui du style en vigueur.
pub fn edit_focus(s: &mut Settings, c: &Config, f: impl Fn(&mut DesktopFocus)) {
    if !edit(s, c, |p| f(&mut p.focus)) {
        let mut v = s.focus.unwrap_or(c.general.desktop_focus);
        f(&mut v);
        s.focus = Some(v);
    }
}

/// Barres de titre du plein bureau : celles du style en vigueur.
pub fn set_bars(s: &mut Settings, c: &Config, on: bool) {
    if !edit(s, c, |p| p.bars = on) {
        s.hyprbars = Some(on);
    }
}

/// Bords du plein bureau : ceux du style en vigueur (« Mes réglages » n'y
/// touche pas).
pub fn set_edges(s: &mut Settings, c: &Config, on: bool) {
    edit(s, c, |p| p.edges = on);
}

/// Rend un champ du focus à son préréglage (`hyprdesk config unset`).
pub fn unset_focus(s: &mut Settings, f: impl Fn(&mut DesktopFocus, &DesktopFocus)) {
    let style = edited_style(s, &Config::default());
    let preset = style.preset().focus;
    if let Some(p) = s.desktop_styles.as_mut().and_then(|a| a.get_mut(style)) {
        f(&mut p.focus, &preset);
    } else if style == Style::Custom
        && let Some(v) = s.focus.as_mut()
    {
        f(v, &preset);
    }
    tidy(s);
}

/// Rend les barres de titre à leur préréglage (`hyprdesk config unset`).
pub fn unset_bars(s: &mut Settings) {
    let style = edited_style(s, &Config::default());
    if let Some(p) = s.desktop_styles.as_mut().and_then(|a| a.get_mut(style)) {
        p.bars = style.preset().bars;
    } else if style == Style::Custom {
        s.hyprbars = None;
    }
    tidy(s);
}

/// Rend les bords à leur préréglage (`hyprdesk config unset`).
pub fn unset_edges(s: &mut Settings) {
    let style = edited_style(s, &Config::default());
    if let Some(p) = s.desktop_styles.as_mut().and_then(|a| a.get_mut(style)) {
        p.edges = style.preset().edges;
    }
    tidy(s);
}

/// Rend un style à ses préréglages (« Rétablir »).
pub fn reset(s: &mut Settings, c: &Config, style: Style) {
    let mut all = s.desktop_styles.unwrap_or(c.general.desktop_styles);
    if let Some(p) = all.get_mut(style) {
        *p = style.preset();
    }
    s.desktop_styles = Some(all);
    tidy(s);
}

/// Des styles sans retouche ne s'écrivent pas.
fn tidy(s: &mut Settings) {
    if s.desktop_styles == Some(Styles::default()) {
        s.desktop_styles = None;
    }
}

/// Le style a été retouché.
pub fn modified(c: &Config, style: Style) -> bool {
    c.general
        .desktop_styles
        .get(style)
        .is_some_and(|p| *p != style.preset())
}

/// `desktop_styles` pour settings.lua : les styles retouchés seulement.
pub fn styles_lua(all: &Styles) -> Option<String> {
    let one = |name: &str, style: Style, p: &Prefs| {
        (*p != style.preset()).then(|| {
            format!(
                "{name} = {{ focus = {}, hyprbars = {}, edges = {} }}",
                focus_lua(&p.focus),
                p.bars,
                p.edges
            )
        })
    };
    let l: Vec<String> = [
        one("windows", Style::Windows, &all.windows),
        one("macos", Style::Macos, &all.macos),
    ]
    .into_iter()
    .flatten()
    .collect();
    (!l.is_empty()).then(|| format!("{{ {} }}", l.join(", ")))
}

/// Table Lua d'un focus du plein bureau.
pub fn focus_lua(f: &DesktopFocus) -> String {
    format!(
        "{{ mode = \"{}\", threshold = {}, swallow_click = {}, on_activate = {}, on_close = \"{}\" }}",
        f.mode.as_str(),
        f.threshold,
        f.swallow_click,
        f.on_activate,
        f.on_close.as_str()
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mouse() -> DesktopFocus {
        DesktopFocus {
            mode: FocusMode::Mouse,
            threshold: 5,
            ..Default::default()
        }
    }

    #[test]
    fn plein_bureau_facon_windows_par_defaut() {
        let mut c = Config::default();
        assert_eq!(style(&c), Style::Windows);
        assert!(
            !c.general.window_profile.full_desktop(),
            "mosaïque d'office"
        );
        // Les réglages d'avant les profils ne décident plus…
        c.general.desktop_focus = mouse();
        assert_eq!(prefs(&c), Style::Windows.preset());
        // … mais restent là, sous « Mes réglages ».
        c.general.full_desktop_style = Style::Custom;
        assert_eq!(prefs(&c).focus, mouse());
        assert!(!prefs(&c).edges && !prefs(&c).bars);
        // Un profil impose son style.
        c.general.window_profile = Profile::Macos;
        assert_eq!(style(&c), Style::Macos);
        assert!(prefs(&c).focus.swallow_click && c.general.window_profile.full_desktop());
    }

    #[test]
    fn hyprdesk_lua_garde_le_dernier_mot() {
        let mut c = Config::default();
        c.general.desktop_focus = mouse();
        c.keys_user.insert("focus".into());
        assert_eq!(prefs(&c).focus, mouse());
        assert!(prefs(&c).bars, "les barres restent celles du style");
    }

    #[test]
    fn chaque_style_garde_ses_retouches() {
        let mut c = Config::default();
        let mut s = Settings::default();
        edit_focus(&mut s, &c, |f| f.mode = FocusMode::Mouse);
        assert_eq!(s.focus, None, "« Mes réglages » n'a pas bougé");
        s.window_profile = Some(Profile::Macos);
        set_bars(&mut s, &c, false);
        let all = s.desktop_styles.unwrap();
        assert_eq!(all.windows.focus.mode, FocusMode::Mouse);
        assert!(all.windows.bars && !all.macos.bars);
        assert_eq!(all.macos.focus, Style::Macos.preset().focus);
        c.general.desktop_styles = all;
        assert!(modified(&c, Style::Windows) && modified(&c, Style::Macos));
        // Rétablir l'un ne touche pas l'autre ; les deux : plus rien d'écrit.
        reset(&mut s, &c, Style::Macos);
        assert_eq!(
            s.desktop_styles.unwrap().windows.focus.mode,
            FocusMode::Mouse
        );
        reset(&mut s, &c, Style::Windows);
        assert_eq!(s.desktop_styles, None);
    }

    #[test]
    fn mes_reglages_ecrit_dans_focus_et_hyprbars() {
        let c = Config::default();
        let mut s = Settings {
            full_desktop_style: Some(Style::Custom),
            ..Default::default()
        };
        edit_focus(&mut s, &c, |f| *f = mouse());
        set_bars(&mut s, &c, true);
        assert_eq!((s.focus, s.hyprbars), (Some(mouse()), Some(true)));
        assert_eq!(s.desktop_styles, None);
        unset_focus(&mut s, |f, p| f.mode = p.mode);
        unset_bars(&mut s);
        assert_eq!(s.focus.unwrap().mode, FocusMode::Hyprland);
        assert_eq!(s.hyprbars, None);
    }

    #[test]
    fn seules_les_retouches_s_ecrivent() {
        let mut all = Styles::default();
        assert_eq!(styles_lua(&all), None);
        all.macos.edges = false;
        let lua = styles_lua(&all).unwrap();
        assert!(lua.starts_with("{ macos = {") && !lua.contains("windows"));
        assert!(lua.contains("edges = false"), "{lua}");
    }

    #[test]
    fn noms() {
        for p in Profile::ALL {
            assert_eq!(Profile::parse(p.as_str()), Some(p));
        }
        for s in Style::ALL {
            assert_eq!(Style::parse(s.as_str()), Some(s));
        }
    }
}
