//! Essais du moteur : analyse, calcul, mise en forme, courbes.

use hyprdesk_calc::courbe::{self, Fenetre, Vue};
use hyprdesk_calc::format::{lisible, nombre};
use hyprdesk_calc::{Angle, Contexte, Genre, Syntaxe, analyser, evaluer};

const FR: Syntaxe = Syntaxe { virgule: true };
const EN: Syntaxe = Syntaxe { virgule: false };

fn rad() -> Contexte {
    Contexte {
        angle: Angle::Radians,
        ..Default::default()
    }
}

/// Résultat affiché (degrés, virgule décimale).
fn c(s: &str) -> String {
    nombre(
        evaluer(s, FR, &Contexte::default()).unwrap_or_else(|e| panic!("{s} : {e:?}")),
        true,
    )
}

fn r(s: &str) -> String {
    nombre(
        evaluer(s, FR, &rad()).unwrap_or_else(|e| panic!("{s} : {e:?}")),
        true,
    )
}

fn erreur(s: &str) -> Genre {
    evaluer(s, FR, &Contexte::default()).unwrap_err().genre
}

#[test]
fn priorites() {
    for (s, v) in [
        ("2+3*4", "14"),
        ("(2+3)*4", "20"),
        ("2^3^2", "512"),
        ("-2^2", "-4"),
        ("(-2)^2", "4"),
        ("2^-1", "0,5"),
        ("2**3", "8"),
        ("10-4-3", "3"),
        ("100/10/2", "5"),
        ("--3", "3"),
        ("2*-3", "-6"),
        ("5²+2³", "33"),
        ("3!²", "36"),
        ("-3 mod 5", "2"),
        ("17 mod 5", "2"),
        ("8÷2×4−1", "15"),
    ] {
        assert_eq!(c(s), v, "{s}");
    }
}

#[test]
fn multiplication_implicite() {
    for (s, v) in [
        ("2(3+4)", "14"),
        ("(1+1)(2+1)", "6"),
        ("2√9", "6"),
        ("3sin(90)", "3"),
        ("2π", "6,28318530718"),
        ("2pi", "6,28318530718"),
    ] {
        assert_eq!(c(s), v, "{s}");
    }
    // Deux nombres côte à côte : une faute, pas un produit.
    assert_eq!(erreur("2 3"), Genre::Inattendu('3'));
    let x = Contexte {
        x: Some(3.0),
        ..rad()
    };
    assert_eq!(evaluer("2x", FR, &x).unwrap(), 6.0);
    assert_eq!(evaluer("2xsqrt(x+1)", FR, &x).unwrap(), 12.0);
}

#[test]
fn decimales_et_arguments() {
    assert_eq!(c("1,5+1.5"), "3");
    assert_eq!(c(",5*4"), "2");
    assert_eq!(c("log(8;2)"), "3");
    assert_eq!(c("max(1,5;2;0)"), "2");
    let en = |s| evaluer(s, EN, &Contexte::default());
    assert_eq!(en("log(8,2)").unwrap(), 3.0);
    assert_eq!(en("max(1.5, 2)").unwrap(), 2.0);
    // Sans virgule décimale, « 1,5 » n'est jamais lu de travers.
    assert!(en("1,5").is_err());
    assert_eq!(erreur("1,2,3"), Genre::NombreInvalide);
}

#[test]
fn exposants_et_constante_e() {
    assert_eq!(c("2e3"), "2000");
    assert_eq!(c("1,5E-3"), "0,0015");
    assert_eq!(c("2e"), "5,43656365692");
    assert_eq!(c("e^1"), "2,71828182846");
    assert_eq!(c("ln(e)"), "1");
}

#[test]
fn pourcentages() {
    assert_eq!(c("200+10%"), "220");
    assert_eq!(c("200-10%"), "180");
    assert_eq!(c("200*10%"), "20");
    assert_eq!(c("50%"), "0,5");
}

#[test]
fn bruit_d_arrondi() {
    assert_eq!(c("0,1+0,2"), "0,3");
    assert_eq!(c("0,1+0,2-0,3"), "0");
    assert_eq!(r("sin(pi)"), "0");
    assert_eq!(r("cos(pi/2)"), "0");
    // Un vrai petit nombre reste ce qu'il est.
    assert_eq!(r("sin(1e-16)"), "1e-16");
    assert_eq!(c("1e-20+1e-21"), "1,1e-20");
}

#[test]
fn trigonometrie() {
    assert_eq!(c("sin(30)"), "0,5");
    assert_eq!(c("cos(60)"), "0,5");
    assert_eq!(c("sin(180)"), "0");
    assert_eq!(c("tan(45)"), "1");
    assert_eq!(c("asin(1)"), "90");
    assert_eq!(r("atan(1)*4"), "3,14159265359");
    assert_eq!(erreur("tan(90)"), Genre::Domaine("tan".into()));
    assert_eq!(erreur("tan(-270)"), Genre::Domaine("tan".into()));
    assert!(evaluer("tan(pi/2)", FR, &rad()).is_err());
    assert_eq!(r("cosh(0)+tanh(0)"), "1");
}

#[test]
fn fonctions() {
    for (s, v) in [
        ("5!", "120"),
        ("0!", "1"),
        ("sqrt(2)^2", "2"),
        ("cbrt(-27)", "-3"),
        ("log(1000)", "3"),
        ("log2(8)", "3"),
        ("abs(-3)", "3"),
        ("round(2,345;1)", "2,3"),
        ("floor(-1,5)+ceil(1,2)", "0"),
        ("ncr(49;6)", "13983816"),
        ("npr(5;2)", "20"),
        ("ncr(3;5)", "0"),
        ("SIN(90)", "1"),
    ] {
        assert_eq!(c(s), v, "{s}");
    }
}

#[test]
fn erreurs() {
    assert_eq!(erreur(""), Genre::Vide);
    assert_eq!(erreur("2+"), Genre::Incomplete);
    assert_eq!(erreur("1/0"), Genre::DivisionParZero);
    assert_eq!(erreur("5 mod 0"), Genre::DivisionParZero);
    assert_eq!(erreur("0^-1"), Genre::DivisionParZero);
    assert_eq!(erreur("√(-1)"), Genre::Domaine("√".into()));
    assert_eq!(erreur("(-8)^(1/3)"), Genre::Domaine("^".into()));
    assert_eq!(erreur("171!"), Genre::TropGrand);
    assert_eq!(erreur("1,5!"), Genre::Domaine("!".into()));
    assert_eq!(erreur("10^400"), Genre::TropGrand);
    assert_eq!(erreur("1e999"), Genre::TropGrand);
    assert_eq!(erreur("toto"), Genre::Inconnu("toto".into()));
    assert_eq!(erreur("sin 30"), Genre::Parenthese("sin".into()));
    assert_eq!(erreur("ncr(5)"), Genre::Arguments("ncr".into()));
    assert_eq!(erreur("2)"), Genre::Inattendu(')'));
    assert_eq!(erreur("x+1"), Genre::SansValeur("x".into()));
    assert_eq!(erreur("ans"), Genre::SansValeur("ans".into()));
    assert_eq!(analyser("12+$", FR).unwrap_err().position, Some(3));
    // La parenthèse de la fin est sous-entendue.
    assert_eq!(c("2*(3+4"), "14");
}

#[test]
fn entrees_hostiles() {
    // Ni débordement de pile, ni panique.
    assert_eq!(erreur(&"(".repeat(1500)), Genre::TropLongue);
    assert_eq!(erreur(&"-".repeat(1500)), Genre::TropLongue);
    assert_eq!(erreur(&"√".repeat(600)), Genre::TropLongue);
    assert_eq!(erreur(&"1+".repeat(5000)), Genre::TropLongue);
    assert_eq!(erreur(&format!("1{}", "!".repeat(1500))), Genre::TropLongue);
    assert_eq!(c(&format!("{}1", "1+".repeat(900))), "901");
    let gauche = format!("{}1{}", "(".repeat(90), "+1)*1".repeat(90));
    assert_eq!(c(&gauche), "91");
    for s in [
        "é", "2é3", "İ", "ß(", "😀", "log2", "log2(", "..", ",", ";", "e e", "1e", "1e+", "²",
    ] {
        let _ = evaluer(s, FR, &rad());
        let _ = evaluer(s, EN, &rad());
    }
}

#[test]
fn affichage() {
    assert_eq!(nombre(-0.0, true), "0");
    assert_eq!(nombre(1.0 / 3.0, true), "0,333333333333");
    assert_eq!(nombre(2.0 / 3.0, false), "0.666666666667");
    assert_eq!(nombre(123456789012.0, false), "123456789012");
    assert_eq!(nombre(999999999999.9, false), "1000000000000");
    assert_eq!(nombre(1e15, false), "1e15");
    assert_eq!(nombre(1.5e-9, true), "1,5e-9");
    assert_eq!(lisible(1234567.891, true), "1\u{202f}234\u{202f}567,891");
    assert_eq!(lisible(-12345.0, false), "-12\u{202f}345");
    assert_eq!(lisible(1234.0, false), "1234");
    // Ce qui est affiché se relit.
    for v in [1.5e300, -2.25e-12, 1234567.891] {
        assert_eq!(evaluer(&nombre(v, true), FR, &rad()).unwrap(), v);
        assert_eq!(evaluer(&lisible(v, true), FR, &rad()).unwrap(), v);
    }
}

#[test]
fn courbes() {
    let f = Fenetre {
        x0: -10.0,
        x1: 10.0,
        y0: -6.0,
        y1: 6.0,
    };
    let t = |s: &str, n| courbe::tracer(&analyser(s, EN).unwrap(), &f, n, &rad());
    assert_eq!(t("x^2", 400).len(), 1);
    // Pente raide mais continue : un seul morceau.
    assert_eq!(t("x^5", 400).len(), 1);
    assert_eq!(t("atan(50x)", 400).len(), 1);
    // Coupée en zéro, que l'échantillon tombe dessus ou non.
    assert_eq!(t("1/x", 400).len(), 2);
    assert_eq!(t("1/x", 401).len(), 2);
    // tan sur [−10, 10] : six asymptotes, sept branches.
    assert_eq!(t("tan(x)", 800).len(), 7);
    // Cinq paliers : −2, −1, 0, 1, et 2 au seul point x = 10.
    assert_eq!(t("floor(x/5)", 400).len(), 5);
    // ln : rien à gauche de zéro.
    let ln = t("ln(x)", 400);
    assert_eq!(ln.len(), 1);
    assert!(ln[0][0].0 > 0.0);
    assert!(t("sqrt(-1-x^2)", 100).is_empty());
}

#[test]
fn vue_du_graphe() {
    let v = Vue::default();
    let f = v.fenetre(800.0, 400.0);
    assert!((f.largeur() - 20.0).abs() < 1e-9 && (f.hauteur() - 10.0).abs() < 1e-9);
    let z = v.zoomee(0.5, 0.5, 2.0, 1.0);
    let g = z.fenetre(800.0, 400.0);
    // Le point visé reste à la même place relative.
    let part = |f: &Fenetre| (2.0 - f.x0) / f.largeur();
    assert!((part(&f) - part(&g)).abs() < 1e-12);
    // Un seul axe : l'autre ne bouge pas.
    let y = v.zoomee(1.0, 0.1, 2.0, 1.0);
    assert_eq!((y.cx, y.ux), (v.cx, v.ux));
    // Zoomer sans fin ne fait pas disparaître l'étendue.
    for k in [0.5, 2.0] {
        let mut p = v;
        for _ in 0..500 {
            p = p.zoomee(k, k, 3.0, 3.0);
        }
        let f = p.fenetre(800.0, 400.0);
        assert!(f.x1 > f.x0 && f.largeur().is_finite());
    }
    assert_eq!(courbe::graduation(20.0, 10.0), 2.0);
    assert_eq!(courbe::graduation(1.0, 10.0), 0.1);
    assert_eq!(courbe::graduation(70.0, 10.0), 5.0);
}
