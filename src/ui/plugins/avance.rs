//! Réglages avancés visibles sans la configuration avancée (MLG-620).
//!
//! La configuration de base masque les onglets et les sections avancés. Deux
//! cas les laissent voir, pour qu'un réglage actif ne soit jamais introuvable :
//!
//! - **modifié** : une valeur y a quitté celle du bureau de départ. Relevé à
//!   l'ouverture du tiroir et à l'arrivée sur une page, pas à chaque image :
//!   remettre la valeur d'origine ne fait pas disparaître le réglage sous le
//!   curseur ;
//! - **cherché** : on y est arrivé par la recherche ou par un lien. Il reste
//!   affiché jusqu'à la fermeture du tiroir.

use std::sync::LazyLock;

use super::{ADVANCED_ONLY, ADVANCED_TABS, SubTab, tabs};
use crate::config::Config;
use crate::ui::App;

/// Ce qui tient un endroit avancé : (paquet, onglet ou intitulé de section).
pub type Place = (&'static str, &'static str);

/// Comment savoir qu'un endroit a été modifié.
pub enum Trace {
    /// Clés de `hyprdesk config`, comparées à celles du bureau de départ.
    Keys(&'static [&'static str]),
    /// Ce que les clés ne disent pas : listes, tables, options de Hyprland.
    Test(fn(&App, &Config) -> bool),
    /// Rien à comparer : une action, un diagnostic, un état du système.
    None,
}

/// Options de Hyprland d'un groupe de `hyprset::GROUPS`, posées par l'utilisateur.
fn hypr_group(app: &App, key: &str) -> bool {
    let set = &app.cfg.general.hypr.options;
    crate::hyprset::GROUPS
        .iter()
        .filter(|(k, _, _)| *k == key)
        .any(|(_, _, paths)| paths.iter().any(|p| set.contains_key(*p)))
}

/// Des options d'effets retouchées à la main : celles que pose le profil de
/// performances en place ne comptent pas.
fn fx_touched(app: &App, paths: impl Iterator<Item = &'static str>) -> bool {
    let set = &app.cfg.general.fx.options;
    let profile = crate::perf::active(set);
    paths.into_iter().any(|p| {
        set.get(p)
            .is_some_and(|v| profile.and_then(|pr| pr.value(p)).as_ref() != Some(v))
    })
}

/// Les surfaces n'ont plus les effets du thème livré qu'elles suivent.
fn surfaces_touched(app: &App, _: &Config) -> bool {
    let th = &app.cfg.general.theme;
    crate::theme::PRESETS
        .iter()
        .find(|p| p.name == th.name)
        .is_some_and(|p| p.effects().iter().any(|(place, e)| th.effect(*place) != *e))
}

/// Chaque endroit avancé et sa trace ; les groupes de `hyprset::GROUPS`
/// repliés dans une page n'y figurent pas, ils se lisent dans le registre.
/// Le test `chaque_endroit_a_sa_trace` refuse un oubli.
pub const PLACES: &[(Place, Trace)] = &[
    (
        ("animations", "courbes"),
        Trace::Test(|a, _| !a.cfg.general.fx.curves.is_empty()),
    ),
    (
        ("animations", "Réglages fins des effets"),
        Trace::Test(|a, _| fx_touched(a, crate::fx::ADVANCED.iter().copied())),
    ),
    (
        ("animations", "Durée, courbe et style de chaque animation"),
        Trace::Test(|a, _| !a.cfg.general.fx.anims.is_empty()),
    ),
    (
        ("animations", "Durée des fondus"),
        Trace::Keys(&["fade_ms", "crossfade_ms"]),
    ),
    (
        ("apps", "Dialogue de fichiers"),
        Trace::Keys(&["file_dialog", "dialog_backdrop"]),
    ),
    (
        ("assistant", "services"),
        Trace::Test(|a, d| a.cfg.general.ai != d.general.ai),
    ),
    (
        ("assistant", "Ouvrir l'assistant"),
        Trace::Keys(&["assistant_mode"]),
    ),
    (
        ("backup", "Exclusions et conservation"),
        Trace::Keys(&[
            "backup.exclude",
            "backup.keep_hourly",
            "backup.keep_daily",
            "backup.keep_weekly",
        ]),
    ),
    (
        ("bar", "Forme, marges, couche et menus"),
        Trace::Keys(&[
            "bar.margin",
            "bar.length",
            "bar.min_length",
            "bar.max_length",
            "bar.alignment",
            "bar.side_margin",
            "bar.layout",
            "bar.radius",
            "bar.padding",
            "bar.item_gap",
            "bar.icon_size",
            "bar.font_size",
            "bar.reserve_space",
            "bar.layer",
            "bar.compact",
            "bar.global_menu",
            "bar.convex.frame_width",
            "bar.convex.radius",
            "bar.convex.duration",
            "bar.convex.attached_panels",
        ]),
    ),
    (
        ("bar", "Modules par type d'écran"),
        Trace::Test(|a, _| a.cfg.bar.as_ref().is_some_and(|b| b.portrait.is_some())),
    ),
    (
        ("bar", "colors"),
        Trace::Test(|a, _| {
            a.cfg
                .bar
                .as_ref()
                .is_some_and(|b| b.colors != crate::config::BarColors::default())
        }),
    ),
    (
        ("bar", "Couleur de chaque module"),
        Trace::Test(|a, _| {
            a.cfg
                .bar
                .as_ref()
                .is_some_and(|b| !b.colors.modules.is_empty())
        }),
    ),
    (
        ("colors", "Gamma par canal"),
        Trace::Test(|a, _| {
            a.cfg
                .general
                .screen_colors
                .values()
                .any(|c| [c.gamma_red, c.gamma_green, c.gamma_blue] != [1.0; 3])
        }),
    ),
    (
        ("colors", "Calibration et image de référence"),
        Trace::Test(|a, _| {
            a.cfg
                .general
                .screen_colors
                .values()
                .any(|c| !c.calibration.is_empty())
        }),
    ),
    (
        ("desktop", "modes"),
        Trace::Test(|a, _| !a.cfg.general.forced_modes.is_empty()),
    ),
    (("desktop", "session"), Trace::Keys(&["clipboard_history"])),
    (("desktop", "dependances"), Trace::None),
    (
        ("desktop", "Focus, barres de titre et voile du mode verre"),
        // Un style de fenêtres (MLG-631) pose le focus et les barres de
        // titre : il n'y a retouche que s'ils s'écartent des siens.
        Trace::Test(|a, d| {
            let mine = crate::window_profile::prefs(&a.cfg);
            let preset = crate::window_profile::style(&a.cfg).preset();
            mine.focus != preset.focus
                || mine.bars != preset.bars
                || touched(&a.cfg, d, &["glass_opacity"])
        }),
    ),
    (
        ("hyprconfig", "environnement"),
        Trace::Test(|a, _| !a.cfg.general.hypr.env.is_empty()),
    ),
    (("hyprconfig", "plugins"), Trace::None),
    (
        ("hyprconfig", "permissions"),
        Trace::Test(|a, _| {
            !a.cfg.general.hypr.permissions.is_empty() || hypr_group(a, "permissions")
        }),
    ),
    (
        ("hyprconfig", "avance"),
        Trace::Test(|a, _| hypr_group(a, "avance")),
    ),
    (
        ("index", "Exclusions, ressources, stockage et rescan"),
        Trace::Keys(&[
            "index.exclude",
            "index.exclude_regex",
            "index.exclude_ext",
            "index.exclude_cat",
            "index.max_size",
            "index.interval",
            "index.resources",
            "index.storage",
        ]),
    ),
    (
        ("input", "peripheriques"),
        Trace::Test(|a, _| !a.cfg.general.hypr.devices.is_empty()),
    ),
    (
        ("input", "Options xkb (grp:alt_shift_toggle, caps:escape…)"),
        Trace::Test(|a, _| {
            a.panel
                .as_ref()
                .and_then(|p| p.input.cur.as_ref())
                .is_some_and(|c| !c.kb_options.is_empty())
        }),
    ),
    (
        (
            "keys",
            "Clavier vers chaque surface, suspension et sortie de secours",
        ),
        Trace::Keys(&[
            "keys.search_desktop",
            "keys.focus_bar",
            "keys.focus_dock",
            "keys.focus_notifications",
            "keys.focus_settings",
            "keys.leave",
            "overview_command",
            "suspend_binds",
        ]),
    ),
    (
        ("launcher", "forme"),
        Trace::Test(|a, d| {
            crate::cli_config::KEYS
                .iter()
                .filter(|k| k.name.starts_with("launcher."))
                .any(|k| k.value(&a.cfg) != k.value(d))
        }),
    ),
    (
        ("launcher", "Plein bureau : un autre raccourci"),
        Trace::Keys(&["keys.search_desktop"]),
    ),
    (
        ("layouts", "Réglages de la disposition"),
        Trace::Test(|a, _| !a.cfg.general.tiling.options.is_empty()),
    ),
    (
        ("layouts", "custom"),
        Trace::Test(|a, _| {
            let t = &a.cfg.general.tiling;
            t.layout
                .iter()
                .chain(t.workspaces.values())
                .any(|l| crate::tiling::CUSTOM.iter().any(|c| c.name == l))
        }),
    ),
    (
        ("lock", "Gestion par hyprdesk et réveil par le volume"),
        Trace::Keys(&["idle_manage", "idle_wake_volume"]),
    ),
    (
        ("modules", "Commande de la tuile Notes"),
        Trace::Test(|a, d| {
            crate::panorama::modules::notes::options(&a.cfg).0
                != crate::panorama::modules::notes::options(d).0
        }),
    ),
    (("panorama", "Aperçu par format"), Trace::None),
    (
        (
            "panorama",
            "Voile, incrustations, navigateur et plein écran",
        ),
        Trace::Test(|a, d| {
            let (c, o) = (&a.cfg.general.panorama, &d.general.panorama);
            touched(
                &a.cfg,
                d,
                &[
                    "panorama.video_dim.scope",
                    "panorama.video_dim.paused",
                    "panorama.video_dim.fade",
                    "panorama.video_dim.hover",
                    "panorama.browser",
                ],
            ) || c.restore_on_fullscreen_exit != o.restore_on_fullscreen_exit
                || c.pip_titles != o.pip_titles
                || c.pip_ignored != o.pip_ignored
        }),
    ),
    (
        ("panorama", "Commande du navigateur"),
        Trace::Keys(&["panorama.browser"]),
    ),
    (
        ("panorama", "Marges, opacités et capteurs"),
        // Un préréglage pose ces valeurs : il n'y a retouche que si elles
        // s'écartent des siennes.
        Trace::Test(|a, _| {
            let d = &a.cfg.general.panorama.design;
            let mut p = crate::panorama::design::Design::default();
            let _ = p.apply_preset(&d.preset);
            [
                (d.card_opacity, p.card_opacity),
                (d.border_opacity, p.border_opacity),
                (d.radius, p.radius),
                (d.gap, p.gap),
                (d.padding, p.padding),
                (d.history_seconds, p.history_seconds),
            ]
            .iter()
            .any(|(x, y)| x != y)
                || d.metrics != p.metrics
        }),
    ),
    (
        ("performance", "gpu"),
        Trace::Keys(&["hyprland_gpu", "gpu"]),
    ),
    (
        ("performance", "hyprdesk"),
        Trace::Keys(&["renderer", "worker_threads"]),
    ),
    (
        ("performance", "Effets un par un"),
        Trace::Test(|a, _| fx_touched(a, crate::perf::items().map(|i| i.path))),
    ),
    (("plugins", "Ajouter un plugin tiers"), Trace::None),
    (
        ("plugins", "Règle polkit d'un seul mot de passe"),
        Trace::None,
    ),
    (
        ("screens", "Mise en miroir de l'image"),
        Trace::Test(|a, _| a.screens.iter().any(|s| s.flipped())),
    ),
    (
        ("screens", "Zone Panorama"),
        Trace::Test(|a, _| a.cfg.general.panorama.zone.is_some()),
    ),
    (
        ("theme", "Matériau, opacité et flou de chaque surface"),
        Trace::Test(surfaces_touched),
    ),
    (
        ("theme", "Rendu du texte"),
        Trace::Keys(&["font_rendering"]),
    ),
    (
        ("theme", "Dimensions et seuil d'alerte"),
        Trace::Keys(&[
            "workspaces.capsule_width",
            "monitoring.threshold",
            "media.cover_size",
        ]),
    ),
    (
        ("theme", "Largeur du panneau"),
        Trace::Keys(&["controls.width"]),
    ),
    (
        ("theme", "Largeur des cartes"),
        Trace::Keys(&["notifications.width"]),
    ),
    (
        ("theme", "Cadrage, retouche et fonds animés"),
        Trace::Keys(&[
            "wallpaper.focal_x",
            "wallpaper.focal_y",
            "wallpaper.saturation",
            "wallpaper.contrast",
            "wallpaper.vignette",
            "wallpaper.speed",
            "wallpaper.fps",
            "wallpaper.glass_tint",
        ]),
    ),
    (
        ("theme", "Densité du panneau"),
        Trace::Keys(&["lock.panel_opacity"]),
    ),
    (
        ("widgets", "Widgets à programmer ou propres à un matériel"),
        Trace::Test(|a, _| {
            a.cfg
                .widgets
                .iter()
                .any(|w| !w.in_bar && super::widgets::EXPERT.contains(&w.type_id.as_str()))
        }),
    ),
    (
        ("windows", "comportement"),
        Trace::Test(|a, _| hypr_group(a, "comportement-fenetres")),
    ),
    (
        ("windows", "groupes"),
        Trace::Test(|a, _| hypr_group(a, "groupes")),
    ),
    (
        ("windows", "Style du plein bureau"),
        Trace::Keys(&["full_desktop_style"]),
    ),
    // Un style n'est pas une retouche : seul un écart avec lui en est une.
    (
        ("windows", "Focus et premier plan"),
        Trace::Test(|a, _| {
            crate::window_profile::prefs(&a.cfg).focus
                != crate::window_profile::style(&a.cfg).preset().focus
        }),
    ),
    (
        ("windows", "Barres de titre et bords"),
        Trace::Test(|a, d| {
            let mine = crate::window_profile::prefs(&a.cfg);
            let preset = crate::window_profile::style(&a.cfg).preset();
            mine.bars != preset.bars
                || mine.edges != preset.edges
                || a.cfg.general.hyprbars_exclude != d.general.hyprbars_exclude
        }),
    ),
    (
        ("windows", "Touches du style et conflits"),
        Trace::Test(|a, _| {
            let off = &a.cfg.general.keys.essentials_off;
            crate::essentials::OF_STYLE
                .iter()
                .any(|id| off.iter().any(|o| o == id))
        }),
    ),
    (
        ("windows", "Règles de couches"),
        Trace::Test(|a, _| {
            a.cfg
                .general
                .hypr
                .rules
                .iter()
                .any(|r| r.kind != crate::hyprset::RuleKind::Window)
        }),
    ),
    (
        (
            "workspaces",
            "Écrans dédiés : seulement leurs workspaces, les autres vont sur l'écran principal",
        ),
        Trace::Keys(&["workspace_dedicated"]),
    ),
];

/// Une de ces clés n'a plus la valeur du bureau de départ.
fn touched(c: &Config, d: &Config, keys: &[&str]) -> bool {
    keys.iter()
        .any(|k| crate::cli_config::value(k, c) != crate::cli_config::value(k, d))
}

/// Configuration du bureau de départ, lue une fois.
fn starter() -> Option<&'static Config> {
    static STARTER: LazyLock<Option<Config>> = LazyLock::new(|| {
        crate::config::starter_config(std::path::Path::new("."))
            .inspect_err(|e| tracing::warn!("{e}"))
            .ok()
    });
    STARTER.as_ref()
}

/// Titres des sections de Hyprland repliées dans une page (`FOLDED_GROUPS`,
/// `ADVANCED_PLACES`), avec leurs options.
pub fn hypr_folds(
    id: &str,
) -> impl Iterator<Item = (&'static str, &'static [&'static str])> + use<'_> {
    super::FOLDED_GROUPS
        .iter()
        .map(|(k, p, _)| (*k, *p))
        .chain(super::ADVANCED_PLACES.iter().map(|(p, _, k)| (*k, *p)))
        .filter(move |(_, p)| *p == id)
        .flat_map(|(key, _)| {
            crate::hyprset::GROUPS
                .iter()
                .filter(move |(k, _, _)| *k == key)
                .map(|(_, title, paths)| (*title, *paths))
        })
}

/// Groupe d'options de Hyprland situé dans un paquet, pour la recherche.
pub struct HyprSection {
    pub tab: Option<&'static str>,
    /// Section avancée qui le contient, s'il est replié.
    pub fold: Option<&'static str>,
    /// Titre affiché au-dessus des options ; `None` : c'est celui du repli.
    pub title: Option<&'static str>,
    pub paths: &'static [&'static str],
}

/// Groupes d'options de Hyprland d'un paquet.
pub fn hypr_sections(id: &'static str) -> Vec<HyprSection> {
    // Onglets entiers tenus par le registre (`App::hyprset_tab`).
    const TABS: &[(&str, &str, &str)] = &[
        ("fenetres", "windows", "apparence"),
        ("comportement-fenetres", "windows", "comportement"),
        ("groupes", "windows", "groupes"),
        ("avance", "hyprconfig", "avance"),
        ("permissions", "hyprconfig", "permissions"),
    ];
    // Groupe, paquet, onglet ; puis : affiché à plat, replié sous son propre
    // titre, ou dans la section de la page.
    enum At {
        Open,
        Own,
        In(&'static str),
    }
    let own = super::FOLDED_GROUPS
        .iter()
        .copied()
        .chain(super::ADVANCED_PLACES.iter().map(|(p, t, k)| (*k, *p, *t)));
    TABS.iter()
        .map(|x| (*x, At::Open))
        .chain(own.map(|x| (x, At::Own)))
        .chain(
            super::MERGED_GROUPS
                .iter()
                .map(|(k, p, t, fold)| ((*k, *p, *t), At::In(fold))),
        )
        .filter(|((_, p, _), _)| *p == id)
        .flat_map(|((key, _, tab), at)| {
            crate::hyprset::GROUPS
                .iter()
                .filter(move |(k, _, _)| *k == key)
                .map(move |(_, name, paths)| {
                    let (fold, title) = match at {
                        At::Open => (None, Some(*name)),
                        At::Own => (Some(*name), None),
                        At::In(fold) => (Some(fold), Some(*name)),
                    };
                    HyprSection {
                        tab: (!tab.is_empty()).then_some(tab),
                        fold,
                        title,
                        paths,
                    }
                })
        })
        .collect()
}

impl App {
    /// Cet endroit avancé a-t-il été modifié ?
    fn adv_touched(&self, (pkg, place): Place) -> bool {
        let own = match PLACES.iter().find(|(p, _)| *p == (pkg, place)) {
            Some((_, Trace::Keys(keys))) => starter().is_some_and(|d| touched(&self.cfg, d, keys)),
            Some((_, Trace::Test(f))) => starter().is_some_and(|d| f(self, d)),
            Some((_, Trace::None)) | None => false,
        };
        // Les options de Hyprland que cette section contient.
        own || super::BUILTIN
            .iter()
            .filter(|i| i.id == pkg)
            .flat_map(|i| hypr_sections(i.id))
            .filter(|s| s.fold == Some(place))
            .flat_map(|s| s.paths)
            .any(|p| self.cfg.general.hypr.options.contains_key(*p))
    }

    /// Relève les endroits modifiés d'un paquet ; ce qui est déjà montré le
    /// reste. Sans objet en configuration avancée : tout y est affiché.
    pub(in crate::ui) fn adv_sweep(&mut self, pkg: &str) {
        if self.advanced() {
            return;
        }
        let places = PLACES
            .iter()
            .map(|(p, _)| *p)
            .chain(
                super::BUILTIN
                    .iter()
                    .flat_map(|i| hypr_folds(i.id).map(|(title, _)| (i.id, title))),
            )
            .filter(|(p, _)| *p == pkg);
        for place in places.collect::<Vec<_>>() {
            if self.adv_touched(place) {
                self.adv_shown.insert(place, true);
            }
        }
    }

    /// Ouverture du tiroir, ou retour à la configuration de base : on repart
    /// des seuls endroits modifiés.
    pub(in crate::ui) fn adv_reset(&mut self) {
        self.adv_shown.clear();
        for i in super::BUILTIN {
            self.adv_sweep(i.id);
        }
    }

    /// Arrivée sur une page : elle s'affiche même réservée à la configuration
    /// avancée (lien, commande), et ses réglages modifiés avec elle.
    pub(in crate::ui) fn adv_arrive(&mut self, pkg: &'static str) {
        if ADVANCED_ONLY.contains(&pkg) && !self.advanced() {
            self.adv_shown.entry((pkg, "")).or_insert(false);
        }
        self.adv_sweep(pkg);
    }

    /// Montre l'endroit d'un résultat de recherche, sans changer de
    /// configuration : la page, l'onglet, puis la section, dépliée.
    pub(in crate::ui) fn adv_reveal(
        &mut self,
        pkg: &'static str,
        tab: Option<&'static str>,
        fold: Option<&'static str>,
    ) {
        if let Some(t) = tab.filter(|t| ADVANCED_TABS.contains(&(pkg, *t))) {
            self.adv_shown.entry((pkg, t)).or_insert(false);
        }
        if let Some(f) = fold {
            self.adv_shown.entry((pkg, f)).or_insert(false);
            // Panorama → Lecteur : chaque section n'existe que dans sa vue.
            match f {
                "Voile, incrustations, navigateur et plein écran" => {
                    self.panorama.sources_kind = "video";
                }
                "Commande du navigateur" => self.panorama.sources_kind = "music",
                _ => {}
            }
            let tab = tab.unwrap_or_else(|| self.subtab(pkg));
            self.adv_open.insert(super::adv_key(pkg, tab, f));
        }
    }

    /// Cet endroit avancé est-il affiché ? (configuration avancée, modifié,
    /// cherché)
    pub(in crate::ui) fn adv_visible(&self, pkg: &str, place: &str) -> bool {
        self.advanced() || self.adv_mark(pkg, place).is_some()
    }

    /// Affiché malgré la configuration de base : `Some(true)` s'il est modifié.
    pub(in crate::ui) fn adv_mark(&self, pkg: &str, place: &str) -> Option<bool> {
        self.adv_shown
            .iter()
            .find(|((p, t), _)| *p == pkg && *t == place)
            .map(|(_, modified)| *modified)
    }

    /// Page affichée : de base, ou avancée avec quelque chose à montrer.
    pub(in crate::ui) fn adv_page_visible(&self, pkg: &str) -> bool {
        super::visible(pkg, self.advanced()) || self.adv_shown.keys().any(|(p, _)| *p == pkg)
    }

    /// Onglets affichés d'un paquet.
    pub(in crate::ui) fn subtabs_shown(&self, pkg: &str) -> Vec<SubTab> {
        tabs(pkg)
            .iter()
            .filter(|(t, _)| !ADVANCED_TABS.contains(&(pkg, *t)) || self.adv_visible(pkg, t))
            .copied()
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Chaque onglet et chaque section avancés disent comment on sait qu'ils
    /// ont été modifiés ; aucune trace ne vise un endroit disparu.
    #[test]
    fn chaque_endroit_a_sa_trace() {
        for p in super::super::BUILTIN {
            for place in super::super::adv_hidden(p.id) {
                assert!(
                    hypr_folds(p.id).any(|(t, _)| t == place.id)
                        || PLACES.iter().any(|(q, _)| *q == (p.id, place.id)),
                    "{}/{} : sans trace dans PLACES",
                    p.id,
                    place.id
                );
            }
        }
        for ((pkg, place), _) in PLACES {
            assert!(
                super::super::adv_hidden(pkg).iter().any(|h| h.id == *place),
                "{pkg}/{place} : endroit inconnu"
            );
        }
    }

    /// Les clés nommées existent, et le bureau de départ se lit.
    #[test]
    fn traces_lisibles() {
        let d = starter().expect("bureau de départ");
        for (place, trace) in PLACES {
            if let Trace::Keys(keys) = trace {
                for k in *keys {
                    assert!(
                        crate::cli_config::value(k, d).is_some(),
                        "{place:?} : clé {k} inconnue"
                    );
                }
            }
        }
    }

    /// Le bureau de départ, retouché par `f`, en configuration de base.
    fn app(f: impl FnOnce(&mut crate::config::General)) -> App {
        let mut app = App::boot_with(
            std::path::PathBuf::from("/tmp/hyprdesk-avance-tests/config.lua"),
            true,
        )
        .0;
        let mut cfg = starter().expect("bureau de départ").clone();
        cfg.general.advanced_settings = false;
        f(&mut cfg.general);
        app.cfg = std::sync::Arc::new(cfg);
        app.screens.clear();
        app.adv_reset();
        app
    }

    /// Bureau de départ : rien d'avancé ne se montre ; un réglage modifié
    /// montre son onglet ou sa section, et seulement eux.
    #[test]
    fn modifie_reste_visible() {
        let a = app(|_| ());
        assert!(a.adv_shown.is_empty(), "{:?}", a.adv_shown);
        assert!(!a.setting_visible("hyprconfig"));

        let a = app(|g| g.glass_opacity = 0.11);
        let focus = "Focus, barres de titre et voile du mode verre";
        assert_eq!(a.adv_mark("desktop", focus), Some(true));
        assert_eq!(a.adv_shown.len(), 1, "{:?}", a.adv_shown);

        let a = app(|g| g.worker_threads = 3);
        let shown = a.subtabs_shown("performance");
        assert!(shown.iter().any(|t| t.0 == "hyprdesk"));
        assert!(!shown.iter().any(|t| t.0 == "gpu"));

        // Option de Hyprland rangée dans la section de la page.
        let a = app(|g| {
            let path = hypr_sections("lock")[0].paths[0];
            g.hypr
                .options
                .insert(path.into(), crate::tiling::OptValue::Bool(true));
        });
        assert_eq!(
            a.adv_mark("lock", "Gestion par hyprdesk et réveil par le volume"),
            Some(true)
        );

        // Une variable d'environnement : la page entière se montre.
        let a = app(|g| g.hypr.env.push(("A".into(), "1".into())));
        assert!(a.setting_visible("hyprconfig"));
        assert!(!a.setting_visible("share"));
    }

    /// Un profil de performances pose des options fines : ce n'est pas une
    /// retouche à la main.
    #[test]
    fn profil_n_est_pas_une_retouche() {
        let profil = |g: &mut crate::config::General| {
            g.fx.options.clear();
            for i in crate::perf::items() {
                if let Some(v) = crate::perf::Profile::Balanced.value(i.path) {
                    g.fx.options.insert(i.path.to_string(), v);
                }
            }
        };
        let a = app(profil);
        assert!(a.adv_shown.is_empty(), "{:?}", a.adv_shown);
        let a = app(|g| {
            profil(g);
            g.fx.options.insert(
                "decoration.blur.noise".into(),
                crate::tiling::OptValue::Num(0.2),
            );
        });
        assert_eq!(
            a.adv_mark("animations", "Réglages fins des effets"),
            Some(true)
        );
    }

    /// Choisir un style de fenêtres n'est pas une retouche ; changer ce qu'il
    /// pose en est une.
    #[test]
    fn style_de_fenetres_n_est_pas_une_retouche() {
        let focus = "Focus, barres de titre et voile du mode verre";
        for style in crate::window_profile::Style::ALL {
            let a = app(|g| g.full_desktop_style = style);
            assert_eq!(a.adv_mark("desktop", focus), None, "{style:?}");
            for s in ["Focus et premier plan", "Barres de titre et bords"] {
                assert_eq!(a.adv_mark("windows", s), None, "{style:?} : {s}");
            }
        }
        let a = app(|g| {
            g.full_desktop_style = crate::window_profile::Style::Macos;
            g.desktop_styles.macos.bars = false;
        });
        assert_eq!(a.adv_mark("desktop", focus), Some(true));
        assert_eq!(
            a.adv_mark("windows", "Barres de titre et bords"),
            Some(true)
        );
        assert_eq!(a.adv_mark("windows", "Focus et premier plan"), None);
    }

    /// Un résultat de recherche montre son endroit jusqu'à la fermeture ;
    /// un lien ouvre une page avancée.
    #[test]
    fn cherche_reste_affiche() {
        let mut a = app(|_| ());
        a.adv_reveal("bar", Some("colors"), Some("Couleur de chaque module"));
        assert_eq!(a.adv_mark("bar", "colors"), Some(false));
        assert!(a.adv_visible("bar", "Couleur de chaque module"));
        assert!(!a.adv_visible("bar", "Modules par type d'écran"));
        a.adv_arrive("hyprconfig");
        assert!(a.setting_visible("hyprconfig"));
        a.adv_reset();
        assert!(a.adv_shown.is_empty());
    }
}
