//! HyprCalc (`hyprdesk-calc`) : calculatrice de hyprdesk — standard, ou
//! scientifique avec son graphe. Avec une expression en argument, elle calcule
//! en ligne de commande, sans fenêtre.

mod app;
mod etat;
mod langue;
mod ui;

use app::{Demande, Mode};
use hyprdesk_calc::{Angle, Contexte, Syntaxe, evaluer, format};

const AIDE: &str = "\
hyprdesk-calc (HyprCalc) — calculatrice : standard, scientifique avec graphe

Usage : hyprcalc [--mode standard|scientifique|graphe] [--plot <f(x)>]…
        hyprcalc [--rad] <expression>     calcule et écrit le résultat

  --mode   mode ouvert au départ (sinon celui de la dernière fois) ;
           graphe : scientifique, les courbes devant
  --plot   trace une fonction de x, plusieurs fois au besoin
  --rad    angles en radians (degrés par défaut)

Exemples : hyprcalc '2*(3+4)'   hyprcalc --rad 'sin(pi/6)'   hyprcalc --plot 'x^2-1'
";

#[derive(Debug, Default)]
struct Ligne {
    demande: Demande,
    radians: bool,
    expression: Option<String>,
}

fn lire(args: &[String]) -> Result<Option<Ligne>, String> {
    let mut l = Ligne::default();
    let mut mots: Vec<&str> = Vec::new();
    let mut it = args.iter();
    while let Some(a) = it.next() {
        let (cle, valeur) = match a.split_once('=') {
            Some((c, v)) if c.starts_with("--") => (c, Some(v.to_string())),
            _ => (a.as_str(), None),
        };
        let mut valeur = || {
            valeur
                .clone()
                .or_else(|| it.next().cloned())
                .ok_or_else(|| format!("{cle} : valeur manquante"))
        };
        match cle {
            "-h" | "--help" | "--aide" => return Ok(None),
            "-V" | "--version" => {
                println!("hyprdesk-calc {}", env!("CARGO_PKG_VERSION"));
                std::process::exit(0);
            }
            "--mode" => {
                let v = valeur()?;
                l.demande.graphe = Mode::graphe(&v);
                l.demande.mode = Some(Mode::lire(&v).ok_or_else(|| format!("mode inconnu : {v}"))?);
            }
            "--plot" | "--tracer" => l.demande.fonctions.push(valeur()?),
            "--rad" | "--radians" => l.radians = true,
            "--" => {
                mots.extend(it.by_ref().map(String::as_str));
            }
            // `hyprcalc -2+3` : un signe devant un nombre n'est pas une option.
            _ if a.starts_with("--")
                || (a.starts_with('-') && a[1..].starts_with(|c: char| c.is_alphabetic())) =>
            {
                return Err(format!("option inconnue : {a}"));
            }
            _ => mots.push(a),
        }
    }
    l.expression = (!mots.is_empty()).then(|| mots.join(" "));
    Ok(Some(l))
}

/// Calcul en ligne de commande. La décimale du résultat est le point, pour
/// les scripts ; l'expression accepte aussi la virgule en français.
fn calculer(expression: &str, radians: bool) -> std::process::ExitCode {
    let ctx = Contexte {
        angle: if radians {
            Angle::Radians
        } else {
            Angle::Degres
        },
        ..Default::default()
    };
    let syntaxe = Syntaxe {
        virgule: langue::fr(),
    };
    match evaluer(expression, syntaxe, &ctx) {
        Ok(v) => {
            println!("{}", format::nombre(v, false));
            std::process::ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("hyprcalc : {}", e.message(langue::fr()));
            if let Some(p) = e.position {
                let avant = expression.get(..p).unwrap_or(expression).chars().count();
                eprintln!("  {expression}\n  {}^", " ".repeat(avant));
            }
            std::process::ExitCode::FAILURE
        }
    }
}

fn main() -> std::process::ExitCode {
    langue::choisir();
    let args: Vec<String> = std::env::args().skip(1).collect();
    let ligne = match lire(&args) {
        Ok(Some(l)) => l,
        Ok(None) => {
            print!("{AIDE}");
            return std::process::ExitCode::SUCCESS;
        }
        Err(e) => {
            eprintln!("hyprdesk-calc : {e}\n\n{AIDE}");
            return std::process::ExitCode::from(2);
        }
    };
    if let Some(e) = &ligne.expression {
        return calculer(e, ligne.radians);
    }
    let mut demande = ligne.demande;
    demande.radians = ligne.radians;
    let resultat = iced::application(
        move || app::App::ouvrir(demande.clone()),
        app::App::update,
        app::App::view,
    )
    .title(app::App::titre)
    .theme(app::App::theme)
    .subscription(app::App::subscription)
    .exit_on_close_request(false)
    .window(iced::window::Settings {
        size: iced::Size::new(960.0, 700.0),
        min_size: Some(iced::Size::new(340.0, 480.0)),
        platform_specific: iced::window::settings::PlatformSpecific {
            application_id: hyprdesk_calc::APP_ID.into(),
            ..Default::default()
        },
        ..Default::default()
    })
    .font(include_bytes!("../../../assets/fonts/mindlog/Mindlog-Regular.ttf").as_slice())
    .font(include_bytes!("../../../assets/fonts/mindlog/Mindlog-SemiBold.ttf").as_slice())
    .default_font(iced::Font::with_name("Mindlog"))
    .run();
    if let Err(e) = resultat {
        eprintln!("hyprdesk-calc : {e}");
        return std::process::ExitCode::FAILURE;
    }
    std::process::ExitCode::SUCCESS
}

#[cfg(test)]
mod tests {
    use super::*;

    fn l(v: &[&str]) -> Result<Option<Ligne>, String> {
        lire(&v.iter().map(|s| s.to_string()).collect::<Vec<_>>())
    }

    #[test]
    fn ligne_de_commande() {
        let a = l(&["--mode", "graph", "--plot=x^2", "--plot", "sin(x)"])
            .unwrap()
            .unwrap();
        assert_eq!(a.demande.mode, Some(Mode::Scientifique));
        assert!(a.demande.graphe);
        assert_eq!(a.demande.fonctions, ["x^2", "sin(x)"]);
        assert!(a.expression.is_none());
        let e = |v: &[&str]| l(v).unwrap().unwrap().expression.unwrap();
        assert_eq!(e(&["2", "+", "3"]), "2 + 3");
        assert_eq!(e(&["-2+3"]), "-2+3");
        assert_eq!(e(&["--", "-e"]), "-e");
        assert!(l(&["--nope"]).is_err());
        assert!(l(&["-z"]).is_err());
        assert!(l(&["--mode"]).is_err());
        assert!(l(&["--help"]).unwrap().is_none());
    }
}
