//! Essais du cœur de HyprNote, sur de vrais fichiers temporaires.

use std::os::unix::fs::{PermissionsExt, symlink};
use std::time::{Duration, Instant};

use hyprdesk_note::annuler::{Copie, Genre, Historique};
use hyprdesk_note::depot::{self, Erreur};
use hyprdesk_note::recherche::{self, occurrences, plier};
use hyprdesk_note::texte::{self, Entree, Prefixe};

#[test]
fn ecrire_garde_mode_et_lien() {
    let d = tempfile::tempdir().unwrap();
    let vrai = d.path().join("vrai.md");
    let lien = d.path().join("lien.md");
    std::fs::write(&vrai, "un").unwrap();
    std::fs::set_permissions(&vrai, std::fs::Permissions::from_mode(0o640)).unwrap();
    symlink(&vrai, &lien).unwrap();
    depot::ecrire(&lien, "deux", "un").unwrap();
    assert!(std::fs::symlink_metadata(&lien).unwrap().is_symlink());
    assert_eq!(std::fs::read_to_string(&vrai).unwrap(), "deux");
    let mode = std::fs::metadata(&vrai).unwrap().permissions().mode();
    assert_eq!(mode & 0o777, 0o640);
    // Aucun fichier temporaire oublié.
    assert_eq!(std::fs::read_dir(d.path()).unwrap().count(), 2);
}

#[test]
fn ecrire_refuse_un_fichier_change() {
    let d = tempfile::tempdir().unwrap();
    let f = d.path().join("a.md");
    std::fs::write(&f, "ailleurs").unwrap();
    assert_eq!(depot::ecrire(&f, "ici", "avant"), Err(Erreur::Change));
    assert_eq!(std::fs::read_to_string(&f).unwrap(), "ailleurs");
    std::fs::remove_file(&f).unwrap();
    assert_eq!(depot::ecrire(&f, "ici", "ailleurs"), Err(Erreur::Disparu));
    assert!(!f.exists());
}

#[test]
fn lire_refuse_ce_qu_il_abimerait() {
    let d = tempfile::tempdir().unwrap();
    let f = |n: &str, o: &[u8]| {
        let p = d.path().join(n);
        std::fs::write(&p, o).unwrap();
        p
    };
    assert_eq!(
        depot::lire(&f("latin.txt", b"caf\xe9")),
        Err(Erreur::PasDuTexte)
    );
    assert_eq!(depot::lire(&f("nul.txt", b"a\0b")), Err(Erreur::PasDuTexte));
    let gros = vec![b'a'; depot::TAILLE_MAX as usize + 1];
    assert_eq!(depot::lire(&f("gros.txt", &gros)), Err(Erreur::TropGros));
    assert_eq!(depot::lire(d.path()), Err(Erreur::PasUnFichier));
    assert_eq!(depot::lire(&d.path().join("rien")), Err(Erreur::Disparu));
    assert_eq!(
        depot::lire(&f("ok.txt", "été\r\n".as_bytes())).unwrap(),
        "été\r\n"
    );
}

#[test]
fn creer_et_renommer_n_ecrasent_rien() {
    let d = tempfile::tempdir().unwrap();
    let dir = d.path().join("Notes");
    let a = depot::creer_libre(&dir, "Courses", "md", "1").unwrap();
    let b = depot::creer_libre(&dir, "Courses", "md", "2").unwrap();
    assert_eq!(a.file_name().unwrap(), "Courses.md");
    assert_eq!(b.file_name().unwrap(), "Courses 2.md");
    assert_eq!(depot::renommer(&b, "Courses"), Err(Erreur::Existe));
    assert_eq!(std::fs::read_to_string(&a).unwrap(), "1");
    assert_eq!(std::fs::read_to_string(&b).unwrap(), "2");
    let c = depot::renommer(&b, "v1.2 finale").unwrap();
    assert_eq!(c.file_name().unwrap(), "v1.2 finale.md");
    let t = depot::renommer(&c, "liste.txt").unwrap();
    assert_eq!(t.file_name().unwrap(), "liste.txt");
    assert_eq!(depot::renommer(&t, "liste").unwrap(), t);
    let r = depot::renommer_libre(&t, "Courses").unwrap();
    assert_eq!(r.file_name().unwrap(), "Courses.txt");
    for n in ["", "  ", "../x", "a/b", ".cache", "a\nb"] {
        assert_eq!(depot::renommer(&r, n), Err(Erreur::NomInvalide), "{n:?}");
    }
}

#[test]
fn lister_les_notes() {
    let d = tempfile::tempdir().unwrap();
    let p = |n: &str| d.path().join(n);
    std::fs::create_dir_all(p("projets/a")).unwrap();
    std::fs::create_dir_all(p(".git")).unwrap();
    for (i, n) in [
        "vieux.md",
        "projets/a/b.TXT",
        "recent.markdown",
        ".cache.md",
        ".git/x.md",
        "image.png",
    ]
    .iter()
    .enumerate()
    {
        std::fs::write(p(n), n).unwrap();
        let t = std::time::SystemTime::UNIX_EPOCH + Duration::from_secs(1000 + i as u64);
        std::fs::File::options()
            .write(true)
            .open(p(n))
            .unwrap()
            .set_modified(t)
            .unwrap();
    }
    // Une boucle de liens ne piège pas le parcours.
    symlink(d.path(), p("boucle")).unwrap();
    let l = depot::lister(d.path());
    let noms: Vec<_> = l
        .iter()
        .map(|n| (n.nom.as_str(), n.dossier.as_str()))
        .collect();
    assert_eq!(noms, [("recent", ""), ("b", "projets/a"), ("vieux", "")]);
    assert!(depot::lister(&p("absent")).is_empty());
    assert!(depot::dans(d.path(), &p("vieux.md")));
    assert!(!depot::dans(&p("projets"), &p("vieux.md")));
}

#[test]
fn nom_tire_du_texte() {
    let n = |s: &str| depot::nom_depuis_texte(s);
    assert_eq!(
        n("\n\n# Courses du mardi\nlait").unwrap(),
        "Courses du mardi"
    );
    assert_eq!(n("- [ ] appeler 12/03").unwrap(), "appeler 12 03");
    assert_eq!(n("../../etc/passwd").unwrap(), "etc passwd");
    assert_eq!(n("   "), None);
    assert_eq!(n("###"), None);
    assert_eq!(n(&"é".repeat(500)).unwrap().chars().count(), 40);
    assert!(n(&"mot ".repeat(50)).unwrap().chars().count() < 61);
}

#[test]
fn recherche_sans_accents() {
    assert_eq!(plier("Œuvre d’ÉTÉ"), "oeuvre d'ete");
    let t = "L'Été, l'ete et l'e\u{301}té";
    let o: Vec<&str> = occurrences(t, "ÉTÉ")
        .iter()
        .map(|r| &t[r.clone()])
        .collect();
    assert_eq!(o, ["Été", "ete", "e\u{301}té"]);
    assert_eq!(occurrences("aaaa", "aa").len(), 2);
    assert!(occurrences("abc", "").is_empty());
    let une = |t, m| occurrences(t, m).pop().unwrap();
    assert_eq!(une("cœur", "coeur"), 0..5);
    // Un morceau de ligature rend la ligature entière, jamais un demi-octet.
    assert_eq!(une("cœur", "e"), 1..3);
}

#[test]
fn recherche_dans_les_notes() {
    let d = tempfile::tempdir().unwrap();
    let w = |n: &str, t: &str| std::fs::write(d.path().join(n), t).unwrap();
    w("Recettes.md", "# Crêpes\nFarine, œufs, lait");
    w("Courses.txt", "lait\npain");
    let l = depot::lister(d.path());
    let c = |q: &str| {
        let mut r: Vec<_> = recherche::chercher(&l, q)
            .into_iter()
            .map(|t| (depot::nom(&t.chemin), t.extrait))
            .collect();
        r.sort();
        r
    };
    assert_eq!(c("lait").len(), 2);
    // Un mot dans le nom, l'autre dans le texte.
    assert_eq!(
        c("recettes OEUFS"),
        [("Recettes".into(), "Farine, œufs, lait".into())]
    );
    assert_eq!(c("courses"), [("Courses".into(), String::new())]);
    assert!(c("lait absent").is_empty());
    assert!(c("  ").is_empty());
}

#[test]
fn annulation_par_groupes() {
    let mut h = Historique::default();
    let t0 = Instant::now();
    let c = |s: &str| Copie {
        texte: s.into(),
        curseur: (0, s.len()),
    };
    let ms = Duration::from_millis;
    h.avant(Genre::Frappe, t0, || c(""));
    h.avant(Genre::Frappe, t0 + ms(100), || c("a"));
    h.avant(Genre::Frappe, t0 + ms(200), || c("ab"));
    h.avant(Genre::Frappe, t0 + ms(3000), || c("abc"));
    h.avant(Genre::Effacement, t0 + ms(3100), || c("abcd"));
    assert_eq!(h.annuler(|| c("abc")).unwrap().texte, "abcd");
    assert_eq!(h.annuler(|| c("abcd")).unwrap().texte, "abc");
    assert_eq!(h.retablir(|| c("abc")).unwrap().texte, "abcd");
    assert_eq!(h.annuler(|| c("abcd")).unwrap().texte, "abc");
    assert_eq!(h.annuler(|| c("abc")).unwrap().texte, "");
    assert!(h.annuler(|| c("")).is_none());
    // Modifier après avoir annulé oublie le futur.
    h.avant(Genre::Autre, t0 + ms(9000), || c(""));
    assert!(!h.peut_retablir());
    for _ in 0..1000 {
        h.avant(Genre::Autre, t0, || c("x"));
    }
    let mut n = 0;
    while h.annuler(|| c("x")).is_some() {
        n += 1;
    }
    assert_eq!(n, 300);
}

#[test]
fn marques() {
    assert_eq!(texte::entourer("mot", "**"), "**mot**");
    assert_eq!(texte::entourer("**mot**", "**"), "mot");
    assert_eq!(texte::entourer("**mot**", "*"), "***mot***");
    assert_eq!(texte::entourer("*mot*", "*"), "mot");
    assert_eq!(texte::entourer("", "**"), "****");
    let p = |l: &[&str], p| texte::prefixer(l, p);
    assert_eq!(p(&["a", "", "  b"], Prefixe::Liste), ["- a", "", "  - b"]);
    assert_eq!(p(&["- a", "", "  - b"], Prefixe::Liste), ["a", "", "  b"]);
    assert_eq!(p(&["- a", "b"], Prefixe::Case), ["- [ ] a", "- [ ] b"]);
    assert_eq!(p(&["- [x] a"], Prefixe::Case), ["a"]);
    assert_eq!(p(&["T"], Prefixe::Titre), ["# T"]);
    assert_eq!(p(&["## T"], Prefixe::Titre), ["### T"]);
    assert_eq!(p(&["### T"], Prefixe::Titre), ["T"]);
    assert_eq!(p(&[""], Prefixe::Liste), ["- "]);
}

#[test]
fn entree_dans_une_liste() {
    let e = |l: &str| texte::entree(l, l.len());
    assert_eq!(e("- a"), Entree::Suite("- ".into()));
    assert_eq!(e("  - [x] a"), Entree::Suite("  - [ ] ".into()));
    assert_eq!(e("9. a"), Entree::Suite("10. ".into()));
    assert_eq!(e("> a"), Entree::Suite("> ".into()));
    assert_eq!(e("- "), Entree::Fin);
    assert_eq!(e("# Titre"), Entree::Simple);
    assert_eq!(e("texte"), Entree::Simple);
    assert_eq!(texte::entree("- a", 0), Entree::Simple);
}

#[test]
fn comptes_et_liens() {
    let c = texte::compter("# Été — deux mots\r\n");
    assert_eq!((c.mots, c.caracteres), (3, 17));
    assert!(texte::lien_sur("https://exemple.org/a?b"));
    assert!(texte::lien_sur("mailto:a@exemple.org"));
    for u in [
        "file:///etc/passwd",
        "javascript:x",
        "a.md",
        "http:",
        "https://a b",
        "-x",
    ] {
        assert!(!texte::lien_sur(u), "{u}");
    }
}

#[test]
fn fins_de_ligne() {
    assert!(texte::en_crlf("a\r\nb\r\n"));
    assert!(!texte::en_crlf("a\r\nb\n"));
    assert!(!texte::en_crlf("a"));
    assert_eq!(texte::vers_crlf("a\r\nb\nc"), "a\r\nb\r\nc");
}
