use crate::{clipboard, selection, transfer, uri};
use std::collections::HashSet;
use std::ffi::OsString;
use std::os::unix::ffi::OsStringExt;
use std::path::{Path, PathBuf};

fn keys() -> Vec<&'static str> {
    vec!["a", "b", "c", "d", "e"]
}

fn set(items: &[&'static str]) -> HashSet<&'static str> {
    items.iter().copied().collect()
}

#[test]
fn click_selects_alone_and_sets_anchor() {
    let mut s = selection::Selection::default();
    s.click(&keys(), 1, false, false);
    s.click(&keys(), 3, false, false);
    assert_eq!(s.selected, set(&["d"]));
    assert_eq!((s.anchor, s.cursor), (Some(3), Some(3)));
}

#[test]
fn ctrl_click_toggles() {
    let mut s = selection::Selection::default();
    s.click(&keys(), 0, false, false);
    s.click(&keys(), 2, false, true);
    assert_eq!(s.selected, set(&["a", "c"]));
    s.click(&keys(), 0, false, true);
    assert_eq!(s.selected, set(&["c"]));
    assert_eq!(s.anchor, Some(0));
}

#[test]
fn shift_click_extends_from_anchor_either_way() {
    let mut s = selection::Selection::default();
    s.click(&keys(), 3, false, false);
    s.click(&keys(), 1, true, false);
    assert_eq!(s.selected, set(&["b", "c", "d"]));
    // L'ancre reste : Maj+clic plus loin repart d'elle.
    s.click(&keys(), 4, true, false);
    assert_eq!(s.selected, set(&["d", "e"]));
}

#[test]
fn ctrl_shift_click_adds_range() {
    let mut s = selection::Selection::default();
    s.click(&keys(), 0, false, false);
    s.click(&keys(), 3, false, true);
    s.click(&keys(), 4, true, true);
    assert_eq!(s.selected, set(&["a", "d", "e"]));
}

#[test]
fn out_of_range_click_changes_nothing() {
    let mut s = selection::Selection::default();
    s.click(&keys(), 1, false, false);
    s.click(&keys(), 9, false, false);
    assert_eq!(s.selected, set(&["b"]));
    assert_eq!(s.cursor, Some(1));
}

#[test]
fn retain_drops_vanished_items() {
    let mut s = selection::Selection::default();
    s.all(&keys());
    s.cursor = Some(4);
    s.retain(&["a", "c"]);
    assert_eq!(s.selected, set(&["a", "c"]));
    assert_eq!(s.cursor, None);
    assert_eq!(s.ordered(&keys()), vec![&"a", &"c"]);
}

#[test]
fn lasso_adds_to_base_only_when_given() {
    let base = set(&["a"]);
    assert_eq!(
        selection::lasso(Some(&base), ["c", "d"]),
        set(&["a", "c", "d"])
    );
    assert_eq!(selection::lasso(None, ["c"]), set(&["c"]));
}

#[test]
fn keeps_multi_selection_for_drag() {
    let selected = set(&["a", "b"]);
    assert!(selection::keeps_for_drag(&selected, &"a", true));
    assert!(!selection::keeps_for_drag(&selected, &"a", false));
    assert!(!selection::keeps_for_drag(&set(&["a"]), &"a", true));
    assert!(!selection::keeps_for_drag(&selected, &"c", true));
}

#[test]
fn transfer_keys_override_volume_rule() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("f");
    std::fs::write(&file, b"x").unwrap();
    let ctrl = transfer::Keys {
        ctrl: true,
        shift: false,
    };
    let shift = transfer::Keys {
        ctrl: false,
        shift: true,
    };
    assert!(!transfer::cut(ctrl, &file, dir.path()));
    assert!(transfer::cut(shift, &file, dir.path()));
    // Même volume : déplacé.
    assert!(transfer::cut(transfer::Keys::default(), &file, dir.path()));
    // Source introuvable : copiée, jamais déplacée à l'aveugle.
    assert!(!transfer::cut(
        transfer::Keys::default(),
        &dir.path().join("absent"),
        dir.path()
    ));
}

#[test]
fn droppable_rejects_self_descendant_and_same_folder() {
    let dest = Path::new("/home/u/Docs");
    let kept = transfer::droppable(
        [
            PathBuf::from("/home/u/Docs"),
            PathBuf::from("/home/u"),
            PathBuf::from("/home/u/Docs/a"),
            PathBuf::from("/home/u/Images/b"),
        ],
        dest,
    );
    assert_eq!(kept, vec![PathBuf::from("/home/u/Images/b")]);
}

#[test]
fn conflicts_when_name_taken() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("taken"), b"").unwrap();
    assert!(transfer::conflicts(
        &[PathBuf::from("/elsewhere/taken")],
        dir.path()
    ));
    assert!(!transfer::conflicts(
        &[PathBuf::from("/elsewhere/free")],
        dir.path()
    ));
}

#[test]
fn uri_round_trip_any_bytes() {
    let raw = PathBuf::from(OsString::from_vec(
        b"/tmp/\xe9t\xc3\xa9 100% #1 ?.txt".to_vec(),
    ));
    let u = uri::from_path(&raw).unwrap();
    assert!(u.starts_with("file:///tmp/"));
    assert!(!u.contains(' ') && !u.contains('#') && !u.contains('?'));
    assert_eq!(uri::to_path(&u), Some(raw));
    assert_eq!(uri::from_path(Path::new("relative")), None);
}

#[test]
fn uri_rejects_remote_and_broken() {
    assert_eq!(uri::to_path("sftp://host/x"), None);
    assert_eq!(uri::to_path("file://host/x"), None);
    assert_eq!(uri::to_path("file:///x%2"), None);
    assert_eq!(
        uri::to_path("file://localhost/a%20b"),
        Some(PathBuf::from("/a b"))
    );
}

#[test]
fn uri_list_skips_comments_and_remote() {
    let text = "# commentaire\r\nfile:///a\r\nhttps://x/y\r\n\r\nfile:///b%20c\r\n";
    assert_eq!(
        uri::parse_list(text),
        vec![PathBuf::from("/a"), PathBuf::from("/b c")]
    );
    let paths = vec![PathBuf::from("/a"), PathBuf::from("/b c")];
    assert_eq!(uri::parse_list(&uri::list(&paths)), paths);
}

#[test]
fn gnome_copied_files_parsed() {
    let files = clipboard::parse_gnome("cut\nfile:///a\nfile:///b").unwrap();
    assert!(files.cut);
    assert_eq!(files.paths, vec![PathBuf::from("/a"), PathBuf::from("/b")]);
    assert!(!clipboard::parse_gnome("copy\nfile:///a").unwrap().cut);
    assert_eq!(clipboard::parse_gnome("move\nfile:///a"), None);
    assert_eq!(clipboard::parse_gnome("copy\n"), None);
}

#[test]
fn cut_mark_only_for_same_files() {
    let dir = tempfile::tempdir().unwrap();
    let paths = vec![PathBuf::from("/a"), PathBuf::from("/b")];
    clipboard::mark(dir.path(), &paths, true).unwrap();
    assert!(clipboard::marked_cut(dir.path(), &paths));
    assert!(!clipboard::marked_cut(dir.path(), &paths[..1]));
    // Une copie efface la marque.
    clipboard::mark(dir.path(), &paths, false).unwrap();
    assert!(!clipboard::marked_cut(dir.path(), &paths));
    clipboard::mark(dir.path(), &paths, false).unwrap();
}

/// Aller-retour par le vrai presse-papiers : à lancer dans une session
/// jetable (`cage` sans écran), jamais dans la sienne, qu'il écraserait :
/// `cargo test -p hyprdesk-files -- --ignored`.
#[test]
#[ignore]
fn live_clipboard_round_trip() {
    let dir = tempfile::tempdir().unwrap();
    let a = dir.path().join("un fichier é");
    let b = dir.path().join("b");
    std::fs::write(&a, b"").unwrap();
    std::fs::write(&b, b"").unwrap();
    let paths = vec![a, b];
    clipboard::write(&paths, true).unwrap();
    std::thread::sleep(std::time::Duration::from_millis(200));
    assert_eq!(clipboard::offers_files(), Some(true));
    let files = clipboard::read().unwrap().unwrap();
    assert_eq!(files.paths, paths);
    assert!(files.cut);
    clipboard::write(&paths, false).unwrap();
    std::thread::sleep(std::time::Duration::from_millis(200));
    assert!(!clipboard::read().unwrap().unwrap().cut);
    // Fichiers coupés par Nautilus.
    let gnome = format!("cut\n{}", uri::from_path(&paths[1]).unwrap());
    let mut child = std::process::Command::new("wl-copy")
        .args(["--type", clipboard::GNOME])
        .stdin(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    use std::io::Write;
    child
        .stdin
        .take()
        .unwrap()
        .write_all(gnome.as_bytes())
        .unwrap();
    child.wait().unwrap();
    std::thread::sleep(std::time::Duration::from_millis(200));
    let files = clipboard::read().unwrap().unwrap();
    assert_eq!(files.paths, vec![paths[1].clone()]);
    assert!(files.cut);
    clipboard::cut_pasted();
    std::thread::sleep(std::time::Duration::from_millis(200));
    assert_eq!(clipboard::read().unwrap(), None);
    assert_eq!(clipboard::offers_files(), Some(false));
}

#[test]
fn bridge_query_round_trip() {
    use crate::bridge;
    let paths = vec![PathBuf::from("/home/u/a b.txt"), PathBuf::from("/x")];
    let copy = transfer::Keys {
        ctrl: true,
        shift: false,
    };
    let line = bridge::query_line(&paths, copy).unwrap();
    assert!(line.starts_with("drop-query copy file:///home/u/a%20b.txt "));
    let rest = line.strip_prefix("drop-query ").unwrap();
    assert_eq!(bridge::parse_query(rest), Some((copy, paths)));
    assert_eq!(bridge::parse_query("auto"), None);
    assert_eq!(bridge::parse_query("jump file:///a"), None);
    assert_eq!(bridge::parse_query("auto https://x"), None);
    assert_eq!(bridge::query_line(&[PathBuf::from("rel")], copy), None);
}

#[test]
fn bridge_reply_round_trip() {
    use crate::bridge::{self, DeskTarget};
    for target in [
        DeskTarget::Folder(PathBuf::from("/home/u/Bureau")),
        DeskTarget::Trash,
        DeskTarget::Taken,
    ] {
        let line = bridge::reply_line(Some(&target));
        assert_eq!(bridge::parse_reply(&format!("{line}\n")), Some(target));
    }
    assert_eq!(bridge::reply_line(None), "none");
    assert_eq!(bridge::parse_reply("none"), None);
    assert_eq!(bridge::parse_reply("démon occupé"), None);
}

#[test]
fn bridge_drop_args() {
    use crate::bridge;
    let args = bridge::drop_args(
        &[PathBuf::from("/a")],
        transfer::Keys {
            ctrl: false,
            shift: true,
        },
        Some("Documents · KFiles"),
    );
    let args: Vec<String> = args.into_iter().map(|a| a.into_string().unwrap()).collect();
    assert_eq!(
        args,
        [
            "drop",
            "--move",
            "--window",
            "Documents · KFiles",
            "--",
            "/a"
        ]
    );
}

#[test]
fn bridge_ghost_lines() {
    use crate::bridge;
    let paths = vec![PathBuf::from("/home/u/a b.txt"), PathBuf::from("/x")];
    let show = bridge::ghost_line(&paths);
    assert_eq!(show, "drag-ghost show file:///home/u/a%20b.txt file:///x");
    let rest = show.strip_prefix("drag-ghost ").unwrap();
    assert_eq!(bridge::parse_ghost(rest), Some(paths));
    assert_eq!(bridge::ghost_line(&[]), "drag-ghost hide");
    assert_eq!(bridge::parse_ghost("hide"), Some(Vec::new()));
    assert_eq!(bridge::parse_ghost("show"), None);
    assert_eq!(bridge::parse_ghost("show https://x"), None);
    assert_eq!(bridge::parse_ghost("jump"), None);
}

/// HIG ICO-11 : le type d'un fichier se lit dans `globs2` (poids, casse,
/// extension composée) et donne ses noms d'icône dans l'ordre freedesktop.
#[test]
fn mime_type_and_icon_names() {
    use crate::icons::MimeDb;
    use std::path::Path;
    let mut db = MimeDb::default();
    db.add_globs(
        "# commentaire\n50:application/gzip:*.gz\n50:application/x-compressed-tar:*.tar.gz\n\
         50:text/x-csrc:*.c\n10:text/x-c:*.c\n50:application/x-zip:*.ZIP\n\
         50:text/x-makefile:Makefile\n60:text/x-readme:README*\n\
         50:text/x-c++src:*.C:cs\n",
    );
    db.add_generic("application/x-zip:package-x-generic\n");
    let t = |n: &str| db.type_of(Path::new(n)).map(str::to_string);
    assert_eq!(
        t("/a/b.tar.gz").as_deref(),
        Some("application/x-compressed-tar")
    );
    assert_eq!(t("/a/b.gz").as_deref(), Some("application/gzip"));
    assert_eq!(
        t("/a/b.c").as_deref(),
        Some("text/x-csrc"),
        "poids le plus fort"
    );
    assert_eq!(
        t("/a/B.Zip").as_deref(),
        Some("application/x-zip"),
        "casse ignorée"
    );
    assert_eq!(t("/a/Makefile"), None, "motifs sans extension ignorés");
    assert_eq!(t("/a/b.C").as_deref(), Some("text/x-c++src"), "drapeau cs");
    assert_eq!(t("/a/.gz"), None, "fichier caché sans extension");
    assert_eq!(
        db.icon_names("application/x-zip"),
        [
            "application-x-zip",
            "package-x-generic",
            "application-x-generic"
        ]
    );
}

/// Icône générique d'un fichier d'après son extension : les sons Ogg,
/// Opus et AAC, et les vidéos QuickTime ou AVI ne sont pas du texte.
#[test]
fn coarse_icon_of_a_file() {
    use crate::icons::coarse;
    use std::path::Path;
    let n = |f: &str| coarse(Path::new(f), false);
    assert_eq!(n("/nulle/part/a.OGA"), "audio-x-generic");
    assert_eq!(n("/nulle/part/a.opus"), "audio-x-generic");
    assert_eq!(n("/nulle/part/a.mov"), "video-x-generic");
    assert_eq!(n("/nulle/part/a.pdf"), "application-pdf");
    assert_eq!(n("/nulle/part/a.inconnu"), "text-x-generic");
    assert_eq!(coarse(Path::new("/nulle/part/d"), true), "folder");
}

/// Un même fichier, les mêmes noms, dans le même ordre, pour le bureau et
/// HyprFiles ; le design passe devant le thème quand il dessine le générique.
#[test]
fn icon_names_of_a_file() {
    use crate::icons::{MimeDb, names_in};
    use std::path::Path;
    let mut db = MimeDb::default();
    db.add_globs(
        "50:application/pdf:*.pdf\n50:image/png:*.png\n50:application/x-blender:*.blend\n",
    );
    assert_eq!(
        names_in(&db, Path::new("/a/b.pdf"), false),
        ["application-pdf", "application-x-generic"]
    );
    assert_eq!(
        names_in(&db, Path::new("/a/b.png"), false),
        ["image-png", "image-x-generic"],
        "le type d'abord, même si le design dessine le générique"
    );
    // Type inconnu du thème comme du design : le type, puis la famille.
    assert_eq!(
        names_in(&db, Path::new("/a/b.blend"), false),
        ["application-x-blender", "application-x-generic"]
    );
    // Sans type connu : rien de précis, le dernier recours suit.
    assert!(names_in(&db, Path::new("/a/b.zzz"), false).is_empty());
    assert_eq!(names_in(&db, Path::new("/a/d"), true), ["folder"]);
}

#[test]
fn xdg_folders_have_their_icon() {
    use crate::icons::user_dirs_in;
    use std::path::{Path, PathBuf};
    let dirs = user_dirs_in(
        "# commentaire\nXDG_MUSIC_DIR=\"$HOME/Musique\"\nXDG_DOWNLOAD_DIR=\"/data/dl/\"\nXDG_PROJECTS_DIR=\"$HOME/\"\nXDG_DESKTOP_DIR=\"$HOME\"\n",
        Path::new("/home/u"),
    );
    assert_eq!(
        dirs,
        [
            (PathBuf::from("/home/u/Musique"), "folder-music"),
            (PathBuf::from("/data/dl"), "folder-download"),
        ],
        "le dossier personnel garde user-home"
    );
}

#[test]
fn system_icon_theme_from_gtk_settings() {
    use crate::icons::theme_in;
    let ini = "[Settings]\ngtk-theme-name=Adwaita\ngtk-icon-theme-name = Tela-dark\n";
    assert_eq!(theme_in(ini).as_deref(), Some("Tela-dark"));
    assert_eq!(
        theme_in("gtk-icon-theme-name=\"Papirus\"").as_deref(),
        Some("Papirus")
    );
    assert_eq!(theme_in("gtk-icon-theme-name=hicolor"), None);
    assert_eq!(theme_in("gtk-icon-theme-name=hyprdesk-smartui"), None);
    assert_eq!(theme_in("[Settings]\ngtk-theme-name=Adwaita\n"), None);
}

/// Un dossier ne retombe jamais sur l'icône d'un document : son image
/// intégrée, la même pour le bureau et HyprFiles.
#[test]
fn folders_never_fall_back_to_a_document() {
    use crate::icons::{bundled, bundled_file, fallback};
    use std::path::Path;
    assert_eq!(fallback(true), None);
    assert_eq!(fallback(false), Some("text-x-generic"));
    let folder = bundled(Path::new("/a/d"), true);
    assert_ne!(folder, bundled(Path::new("/a/d"), false));
    assert_eq!(
        bundled(Path::new("/a/b.PNG"), false),
        bundled(Path::new("/a/c.jpg"), false)
    );
    let cache = tempfile::tempdir().unwrap();
    // SAFETY : seul test de la crate à toucher XDG_CACHE_HOME.
    unsafe { std::env::set_var("XDG_CACHE_HOME", cache.path()) };
    let file = bundled_file(Path::new("/a/d"), true).unwrap();
    assert!(file.starts_with(cache.path()));
    assert_eq!(std::fs::read(&file).unwrap(), folder);
    assert_eq!(
        bundled_file(Path::new("/a/e"), true),
        Some(file),
        "même image, même fichier"
    );
}

#[cfg(feature = "theme")]
#[test]
fn icone_du_design_avant_le_theme() {
    use hyprdesk_theme_client::desktop::{Preferences, SCHEMA, smartui_apps};
    let d = tempfile::tempdir().unwrap();
    let apps = smartui_apps(d.path());
    let pack = apps.parent().unwrap().join("mimetypes");
    std::fs::create_dir_all(&pack).unwrap();
    std::fs::create_dir_all(&apps).unwrap();
    std::fs::write(pack.join("text-x-generic.svg"), "<svg/>").unwrap();
    let mut p = Preferences {
        schema: SCHEMA,
        smartui: true,
        icon_theme: None,
        font: None,
        text_scale: 1.0,
        language: "fr".into(),
        terminal: Vec::new(),
        index_socket: None,
        icons_stamp: 0,
        smartui_pack: true,
        window_profile: None,
        reduced_motion: false,
    };
    let trouve = crate::icons::find("text-x-generic", Some(&p), &apps, 48);
    assert_eq!(trouve, Some(pack.join("text-x-generic.svg")));
    // Pack coupé : plus le design, la recherche passe au thème.
    p.smartui_pack = false;
    assert_eq!(crate::icons::find_design("text-x-generic", &p, &apps), None);
    // Un nom qu'aucun thème n'a.
    assert_eq!(
        crate::icons::find("hyprnote-essai-introuvable", None, &apps, 48),
        None
    );
}

#[test]
fn recherche_langage() {
    use crate::search::{Criterion, Query, category, sensitive};
    let q = Query::parse(r#"rapport ext:md OR content:"mot clé" NOT path:archive"#).unwrap();
    // Branche 1 : nom « rapport » et extension md.
    let nom_md = |c: &Criterion| {
        matches!(c, Criterion::Name(n) if n == "rapport")
            || matches!(c, Criterion::Extension(e) if e == "md")
    };
    assert!(q.matches(nom_md));
    // Branche 2 : contenu, hors d'un chemin « archive ».
    assert!(q.matches(|c| matches!(c, Criterion::Content(_))));
    assert!(!q.matches(|c| matches!(c, Criterion::Content(_) | Criterion::Path(_))));
    assert_eq!(q.contents(), ["mot clé"]);
    assert!(!q.needs_tags());
    assert!(Query::parse("tag:rouge").unwrap().requires_tag());
    for faux in [
        "\"ouvert",
        "NOT",
        "OR",
        "size:12zz",
        "modified:demain",
        "x:y",
    ] {
        assert!(Query::parse(faux).is_err(), "{faux}");
    }
    assert!(
        sensitive(std::ffi::OsStr::new(".git")) && sensitive(std::ffi::OsStr::new(".env.local"))
    );
    assert!(!sensitive(std::ffi::OsStr::new("src")));
    assert_eq!(category(std::path::Path::new("a.YML")), "text");
    assert_eq!(category(std::path::Path::new("a.bin")), "file");
}
