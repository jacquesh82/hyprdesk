//! Réglages → Fenêtres → Style : les gestes de base du style choisi, en
//! quatre cartes — la fenêtre, le workspace, son zoom, l'écran.
//!
//! Rien ne se règle ici : chaque carte dit la touche qui agit maintenant,
//! d'après l'analyse des raccourcis (`keymap::Report`). Une touche coupée ou
//! prise ailleurs n'est pas montrée comme si elle marchait. Le détail et les
//! conflits sont dans les sections avancées de la page et dans Raccourcis.

use iced::widget::{Space, button, column, container, row};
use iced::{Alignment, Color, Element, Length};

use super::style::{Msg, wrap};
use crate::config::Keys;
use crate::essentials::{State, pretty};
use crate::i18n::{text, tr};
use crate::keymap::Report;
use crate::ui::{App, Msg as UiMsg};

/// Une action et ce qui la fait ; `None` : aucune touche.
type Geste = (&'static str, Option<String>);

/// Un objet que l'on manipule, et ses gestes.
#[derive(Debug, Clone, PartialEq)]
struct Carte {
    titre: &'static str,
    gestes: Vec<Geste>,
}

/// Les combinaisons en vigueur d'un essentiel, lisibles.
fn essentiel(r: &Report, id: &str, details: &[&str]) -> Vec<String> {
    r.essentials
        .iter()
        .filter(|l| l.id == id && (details.is_empty() || details.contains(&l.detail.as_str())))
        .filter_map(|l| match &l.state {
            State::Present { combo, .. } => Some(pretty(combo)),
            State::Installed | State::TakenOver => Some(pretty(&l.combo)),
            State::Taken { .. } | State::Off => None,
        })
        .collect()
}

/// Un raccourci de hyprdesk (`keys.overview`) : rien s'il est vide ou gêné.
fn du_bureau(r: &Report, cle: &str, combo: &str) -> Vec<String> {
    if combo.trim().is_empty() || r.issue_for(cle).is_some() {
        return Vec::new();
    }
    vec![pretty(combo)]
}

/// Sens d'un appel du zoom du plan de Kinesis.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Zoom {
    Reculer,
    Approcher,
    Cent,
}

/// Le sens de `scale("out")`. Kinesis ne dit pas les arguments de ses
/// raccourcis d'origine (`scale`) : leur touche les distingue, celles qu'il
/// pose par leur place, juste après le 0, et le 0 lui-même.
fn zoom(call: &str, touche: &str) -> Option<Zoom> {
    let suite = call.strip_prefix("scale")?;
    match suite {
        "" => match touche {
            "code:20" => Some(Zoom::Reculer),
            "code:21" => Some(Zoom::Approcher),
            "code:19" => Some(Zoom::Cent),
            _ => None,
        },
        _ if suite.contains("out") => Some(Zoom::Reculer),
        _ if suite.contains("in") => Some(Zoom::Approcher),
        _ if suite.contains("(100") => Some(Zoom::Cent),
        _ => None,
    }
}

/// Combinaisons du compositeur dont l'appel et la touche conviennent.
fn du_compositeur(r: &Report, f: impl Fn(&str, &str) -> bool) -> Vec<String> {
    r.hyprland
        .iter()
        .filter(|l| l.outside)
        .filter(|l| {
            let touche = l.bind.as_ref().map_or("", |(_, k)| k.as_str());
            f(&l.call, touche)
        })
        .map(|l| l.combo.clone())
        .collect()
}

/// Des combinaisons en une ligne : les modificateurs communs une seule fois
/// (« SUPER + ← / → / ↑ / ↓ »).
fn ensemble(combos: Vec<String>) -> Option<String> {
    let coupe = |c: &str| {
        c.rsplit_once(" + ")
            .map_or((String::new(), c.to_string()), |(m, k)| {
                (m.into(), k.into())
            })
    };
    let mods = coupe(combos.first()?).0;
    if mods.is_empty() || combos.iter().any(|c| coupe(c).0 != mods) {
        return Some(combos.join(" · "));
    }
    let touches: Vec<String> = combos.iter().map(|c| coupe(c).1).collect();
    Some(format!("{mods} + {}", touches.join(" / ")))
}

/// La rangée des chiffres : « ALT + 1 … 9 ».
fn chiffres(combos: Vec<String>) -> Option<String> {
    let premier = combos.first()?.clone();
    let mods = premier.rsplit_once(" + ").map(|(m, _)| m.to_string());
    let dernier = combos
        .iter()
        .filter_map(|c| c.rsplit_once(" + "))
        .rfind(|(m, _)| Some(*m) == mods.as_deref())
        .map(|(_, k)| k.to_string());
    Some(match dernier {
        Some(k) if combos.len() > 1 => format!("{premier} … {k}"),
        _ => premier,
    })
}

/// Le premier choix qui a une touche.
fn sinon(a: Vec<String>, b: impl FnOnce() -> Vec<String>) -> Vec<String> {
    if a.is_empty() { b() } else { a }
}

/// Une action à deux sens : les touches si les deux marchent, sinon la
/// molette ; à défaut, ce qu'il reste.
fn deux_sens(touches: Vec<String>, molette: Vec<String>) -> Vec<String> {
    if touches.len() >= 2 || molette.len() < 2 && !touches.is_empty() {
        touches
    } else {
        molette
    }
}

/// Les cartes, d'après les raccourcis en vigueur. Le zoom n'en a une que si
/// le compositeur sait zoomer un workspace.
fn cartes(r: &Report, k: &Keys) -> Vec<Carte> {
    let ess = |id, d: &[&str]| essentiel(r, id, d);
    let ancrer = ess("snap", &[]);
    let fenetre = Carte {
        titre: "Fenêtre",
        gestes: vec![
            (
                "Passer à une autre",
                ensemble(sinon(ess("style-switch", &["suivant"]), || {
                    du_bureau(r, "keys.switch", &k.switch)
                })),
            ),
            if ancrer.is_empty() {
                ("Aller à la voisine", ensemble(ess("focus", &[])))
            } else {
                ("Ancrer à un bord", ensemble(ancrer))
            },
            ("Déplacer", ensemble(ess("mouse", &["déplacer"]))),
            (
                "Redimensionner",
                ensemble(ess("mouse", &["redimensionner"])),
            ),
            (
                "Fermer",
                ensemble(sinon(ess("style-close", &[]), || ess("close", &[]))),
            ),
        ],
    };
    let workspace = Carte {
        titre: "Workspace",
        gestes: vec![
            ("Aller à un workspace", chiffres(ess("ws", &[]))),
            ("Y envoyer la fenêtre", chiffres(ess("ws-move", &[]))),
            (
                "Suivant, précédent",
                ensemble(deux_sens(ess("ws-step", &[]), ess("ws-wheel", &[]))),
            ),
            (
                "Les voir tous",
                ensemble(du_bureau(r, "keys.overview", &k.overview)),
            ),
        ],
    };
    let ecran = Carte {
        titre: "Écran",
        gestes: vec![
            ("Passer à l'écran suivant", ensemble(ess("mon-focus", &[]))),
            ("Y envoyer la fenêtre", ensemble(ess("mon-window", &[]))),
            (
                "Y envoyer le workspace",
                ensemble(ess("mon-workspace", &[])),
            ),
        ],
    };
    let mut v = vec![fenetre, workspace];
    v.extend(carte_zoom(r));
    v.push(ecran);
    v
}

fn carte_zoom(r: &Report) -> Option<Carte> {
    let molette = essentiel(r, "space-zoom", &[]);
    let vers = |z: Zoom| du_compositeur(r, move |c, t| zoom(c, t) == Some(z));
    let appel = |nom: &'static str| {
        ensemble(du_compositeur(r, move |c, _| {
            c == nom || c.strip_prefix(nom).is_some_and(|s| s.starts_with('('))
        }))
    };
    // Posées par leur place, ces deux touches changent de signe selon le
    // clavier (« - » et « = » en QWERTY, « ) » et « = » en AZERTY).
    let lisible = |c: Vec<String>, place: &str| {
        c.into_iter()
            .map(|c| match c.rsplit_once(" + ") {
                Some((m, "code:20" | "code:21")) => format!("{m} + {}", tr(place)),
                _ => c,
            })
            .collect::<Vec<_>>()
    };
    let gestes = vec![
        (
            "Reculer",
            ensemble(lisible(vers(Zoom::Reculer), "1re touche après le 0")),
        ),
        (
            "S'approcher",
            ensemble(lisible(vers(Zoom::Approcher), "2e touche après le 0")),
        ),
        ("À la molette", ensemble(molette)),
        ("Revenir à 100 %", ensemble(vers(Zoom::Cent))),
        ("Voir tous les écrans", appel("atlas")),
        ("Déplacer la vue", appel("pan")),
    ];
    gestes.iter().any(|(_, k)| k.is_some()).then_some(Carte {
        titre: "Zoom du workspace",
        gestes,
    })
}

impl App {
    fn carte_gestes(&self, c: Carte) -> Element<'_, UiMsg> {
        let ink = self.ink();
        let fg = ink.fg;
        let mut col = column![
            iced::widget::text(tr(c.titre))
                .font(self.title_font())
                .size(crate::ui::tokens::ts(15.0))
                .color(fg)
        ]
        .spacing(8);
        for (action, touches) in c.gestes {
            let mot = |s: String, c: Color| {
                iced::widget::text(s)
                    .font(self.font)
                    .size(crate::ui::tokens::ts(12.0))
                    .color(c)
            };
            let droite: Element<'_, UiMsg> = match touches {
                Some(t) => container(mot(t, fg))
                    .padding([2, 8])
                    .style(move |_| container::Style {
                        background: Some(Color { a: 0.08, ..fg }.into()),
                        border: iced::Border::default().rounded(6),
                        ..Default::default()
                    })
                    .into(),
                None => mot(tr("aucune touche").to_string(), ink.dim).into(),
            };
            col = col.push(
                row![
                    mot(tr(action).to_string(), ink.dim).width(Length::Fill),
                    droite,
                ]
                .spacing(10)
                .align_y(Alignment::Center),
            );
        }
        container(col)
            .padding(12)
            .width(Length::FillPortion(1))
            .style(move |_| container::Style {
                border: iced::Border::default()
                    .rounded(12)
                    .width(1)
                    .color(Color { a: 0.15, ..fg }),
                ..Default::default()
            })
            .into()
    }

    /// Les cartes, deux par rangée ; une seule dans un volet étroit.
    pub(super) fn gestes_de_base(&self) -> Element<'_, UiMsg> {
        let par_rangee = if self.panel_width() < 900.0 { 1 } else { 2 };
        let mut col = column![self.section("Gestes de base")].spacing(12);
        // Le démon n'a pas encore lu les raccourcis.
        if self.key_report.essentials.is_empty() {
            return col
                .push(
                    text("Les raccourcis ne sont pas encore lus.")
                        .font(self.font)
                        .size(crate::ui::tokens::ts(12.0))
                        .color(self.ink().dim),
                )
                .into();
        }
        let mut cartes = cartes(&self.key_report, &self.cfg.general.keys).into_iter();
        loop {
            let rangee: Vec<_> = cartes.by_ref().take(par_rangee).collect();
            if rangee.is_empty() {
                break;
            }
            let vides = par_rangee - rangee.len();
            let mut r = row(rangee.into_iter().map(|c| self.carte_gestes(c))).spacing(12);
            for _ in 0..vides {
                r = r.push(Space::new().width(Length::FillPortion(1)));
            }
            col = col.push(r);
        }
        col.push(row![
            Space::new().width(Length::Fill),
            self.focusable(
                button(
                    text("Changer les touches…")
                        .font(self.font)
                        .size(crate::ui::tokens::ts(12.0))
                )
                .padding([4, 10])
                .style(button::secondary)
                .on_press(wrap(Msg::Touches))
            ),
        ])
        .into()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::window_profile::Style;

    /// Les raccourcis d'origine de Kinesis, tels que `j/binds` les donne.
    fn kinesis() -> serde_json::Value {
        let b = |m: u32, key: &str, code: u32, d: &str| {
            serde_json::json!({ "submap": "", "description": "", "modmask": m, "key": key,
                "keycode": code, "dispatcher": format!("HL.Dispatcher({d})") })
        };
        let mut v = vec![
            b(8, "", 20, "scale"),
            b(8, "", 21, "scale"),
            b(8, "", 19, "scale"),
            b(8, "A", 0, "atlas"),
            b(8, "mouse:272", 0, "pan"),
            b(8, "Right", 0, "focus"),
            b(8, "Left", 0, "focus"),
        ];
        for c in 10..19 {
            v.push(b(8, "", c, "focus"));
            v.push(b(9, "", c, "move"));
        }
        v.into()
    }

    fn rapport(binds: &serde_json::Value, keys: &Keys, look: Style) -> Report {
        // Ce que `raccourcis::sources` relève : l'action, sans arguments.
        let source: Vec<_> = binds
            .as_array()
            .unwrap()
            .iter()
            .map(|b| crate::keymap::SourceBind {
                combo: (
                    b["modmask"].as_u64().unwrap() as u32,
                    crate::hypr::bind_key(b).unwrap(),
                ),
                line: 0,
                action: b["dispatcher"]
                    .as_str()
                    .unwrap()
                    .trim_start_matches("HL.Dispatcher(")
                    .trim_end_matches(')')
                    .into(),
                call: String::new(),
                file: crate::declarations::raccourcis::ORIGINE.into(),
            })
            .collect();
        let mut r = crate::keymap::analyse(keys, true, binds, &source).0;
        r.essentials = crate::essentials::plan(keys, binds, &source, &[], look);
        r.hyprland = crate::essentials::inventory(binds, &source);
        r
    }

    fn touche(c: &[Carte], titre: &str, action: &str) -> Option<String> {
        c.iter()
            .find(|c| c.titre == titre)
            .and_then(|c| c.gestes.iter().find(|(a, _)| *a == action))
            .unwrap_or_else(|| panic!("{titre} / {action} absent"))
            .1
            .clone()
    }

    #[test]
    fn sous_kinesis_les_quatre_cartes() {
        let k = Keys::default();
        let c = cartes(&rapport(&kinesis(), &k, Style::Windows), &k);
        assert_eq!(c.len(), 4);
        let t = |titre, action| touche(&c, titre, action);
        let dit = |s: &str| Some(s.to_string());
        assert_eq!(t("Fenêtre", "Passer à une autre"), dit("ALT + Tab"));
        assert_eq!(t("Fenêtre", "Fermer"), dit("ALT + F4"));
        assert_eq!(
            t("Fenêtre", "Ancrer à un bord"),
            dit("SUPER + ← / → / ↑ / ↓")
        );
        assert_eq!(t("Workspace", "Aller à un workspace"), dit("ALT + 1 … 9"));
        // ALT + flèches prises par Kinesis : la molette, qui marche.
        let molette = t("Workspace", "Suivant, précédent").unwrap();
        assert!(molette.contains(&pretty("mouse_down")), "{molette}");
        let zoom = "Zoom du workspace";
        assert_eq!(t(zoom, "Revenir à 100 %"), dit("ALT + 0"));
        assert_eq!(t(zoom, "Voir tous les écrans"), dit("ALT + A"));
        for a in ["Reculer", "S'approcher", "Déplacer la vue"] {
            assert!(!t(zoom, a).unwrap().contains("code:"), "{a}");
        }
        assert_eq!(t("Écran", "Y envoyer la fenêtre"), dit("ALT + SUPER + ;"));
    }

    /// Hyprland ne zoome pas un workspace : pas de carte. Une touche coupée
    /// ne se montre pas.
    #[test]
    fn sous_hyprland_sans_zoom() {
        let k = Keys {
            essentials_off: vec!["mon-focus".into()],
            ..Default::default()
        };
        let c = cartes(&rapport(&serde_json::json!([]), &k, Style::Macos), &k);
        assert!(c.iter().all(|c| c.titre != "Zoom du workspace"));
        assert_eq!(touche(&c, "Écran", "Passer à l'écran suivant"), None);
        assert_eq!(touche(&c, "Fenêtre", "Fermer"), Some("SUPER + W".into()));
    }

    /// Une seule flèche libre ne dit pas « suivant, précédent ».
    #[test]
    fn un_seul_sens_cede_a_la_molette() {
        let v = |l: &[&str]| l.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert_eq!(deux_sens(v(&["a"]), v(&["c", "d"])), v(&["c", "d"]));
        assert_eq!(deux_sens(v(&["a", "b"]), v(&["c", "d"])), v(&["a", "b"]));
        assert_eq!(deux_sens(v(&["a"]), v(&[])), v(&["a"]));
    }

    #[test]
    fn sens_du_zoom() {
        assert_eq!(zoom("scale(\"out\")", "x"), Some(Zoom::Reculer));
        assert_eq!(zoom("scale(\"in\")", "x"), Some(Zoom::Approcher));
        assert_eq!(zoom("scale(100)", "x"), Some(Zoom::Cent));
        assert_eq!(zoom("scale", "code:20"), Some(Zoom::Reculer));
        assert_eq!(zoom("scale", "x"), None);
        assert_eq!(zoom("focus", "code:20"), None);
    }

    /// Textes choisis à l'affichage : le test du catalogue ne les voit pas.
    #[test]
    fn textes_traduits() {
        let k = Keys::default();
        let mut mots = vec!["1re touche après le 0", "2e touche après le 0"];
        for s in Style::ALL {
            for c in cartes(&rapport(&kinesis(), &k, s), &k) {
                mots.push(c.titre);
                mots.extend(c.gestes.iter().map(|(a, _)| *a));
            }
        }
        mots.retain(|m| !crate::i18n::has_english(m));
        assert!(mots.is_empty(), "sans traduction : {mots:#?}");
    }
}
