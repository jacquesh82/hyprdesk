use crate::{
    browser::{Slot, visible},
    cli,
    config::{self, SavedTab},
    fs::{self as scout_fs, Cancel},
    model::{Kind, Mode, Place, Sort, encode_path},
    operations::{self, Collision, Operation},
    preview,
};
use std::time::Duration;
use std::{
    ffi::OsString,
    fs,
    os::unix::{ffi::OsStringExt, fs::symlink},
    path::{Path, PathBuf},
    sync::atomic::Ordering,
    time::Instant,
};

fn scan(path: &Path) -> Vec<crate::model::Entry> {
    scout_fs::list(
        &Place::Local(path.to_owned()),
        false,
        Sort::Name,
        false,
        &Cancel::default(),
        None,
    )
    .unwrap()
    .entries
}

#[test]
fn scan_keeps_raw_names_symlinks_and_natural_order() {
    let temp = tempfile::tempdir().unwrap();
    for name in [
        "image1",
        "image12",
        "image2",
        ".hidden",
        "with spaces & symbols",
    ] {
        fs::write(temp.path().join(name), "").unwrap();
    }
    let raw = OsString::from_vec(b"\xff-file".to_vec());
    fs::write(temp.path().join(&raw), "").unwrap();
    symlink("missing", temp.path().join("bad-link")).unwrap();
    symlink(".", temp.path().join("loop")).unwrap();
    let entries = scan(temp.path());
    assert_eq!(entries.len(), 7);
    assert!(entries.iter().any(|entry| entry.name == raw));
    assert!(
        entries
            .iter()
            .any(|entry| entry.name == "bad-link" && entry.link)
    );
    assert!(entries[0].link && entries[0].kind == Kind::Directory);
    let sorted: Vec<_> = entries
        .iter()
        .filter(|entry| entry.label.starts_with("image"))
        .map(|entry| entry.label.as_str())
        .collect();
    assert_eq!(sorted, ["image1", "image2", "image12"]);
}

#[test]
fn selection_keeps_distinct_non_utf8_paths() {
    let temp = tempfile::tempdir().unwrap();
    for prefix in [0xfe, 0xff] {
        fs::write(temp.path().join(OsString::from_vec(vec![prefix, b'x'])), "").unwrap();
    }
    let mut slot = Slot::new(Place::Local(temp.path().into()));
    slot.entries = scan(temp.path());
    assert_eq!(slot.entries[0].label, slot.entries[1].label);
    slot.select(0, false, false);
    slot.select(1, true, false);
    assert_eq!(slot.selected.len(), 2);
    slot.select(0, false, true);
    assert_eq!(slot.selected.len(), 1);
}

#[test]
fn virtual_window_stays_bounded_anywhere_in_large_listing() {
    for offset in [0., 10., 56_000., 1_600_000., 3_199_900., 4_000_000.] {
        let range = visible(100_000, 32., offset, 700.);
        assert!(range.len() <= 30);
        assert!(range.start <= range.end && range.end <= 100_000);
    }
}

#[test]
fn xdg_session_roundtrips_raw_path_atomically() {
    let temp = tempfile::tempdir().unwrap();
    let file = temp.path().join("state/session.json");
    let path = PathBuf::from(OsString::from_vec(b"/tmp/\xff with spaces".to_vec()));
    config::save(&file, &SavedTab::new(&path, Mode::Columns)).unwrap();
    assert_eq!(
        config::read::<SavedTab>(&file)
            .unwrap()
            .unwrap()
            .into_path(),
        (path, Mode::Columns)
    );
    assert_eq!(fs::read_dir(file.parent().unwrap()).unwrap().count(), 1);
}

#[test]
fn local_uris_keep_bytes_and_validate_authority() {
    assert_eq!(
        encode_path(&cli::from_uri("file://localhost/tmp/%ff%20x".as_ref()).unwrap()),
        b"/tmp/\xff x"
    );
    for uri in [
        "file://elsewhere/tmp/x",
        "file:///tmp/a%00z",
        "file:///tmp/%3",
        "file:///tmp/x#fragment",
    ] {
        assert!(cli::from_uri(uri.as_ref()).is_none());
    }
}

#[test]
fn search_filters_and_leaves_symlink_loops_and_credentials_out() {
    let temp = tempfile::tempdir().unwrap();
    for (name, content) in [
        ("example.rs", "fn main() {}"),
        ("other.rs", "unrelated"),
        ("a report.pdf", "b"),
        (".env.txt", "fn main"),
    ] {
        fs::write(temp.path().join(name), content).unwrap();
    }
    symlink(".", temp.path().join("cycle")).unwrap();
    let place = Place::Search {
        backend: crate::plugins::SearchBackend::Direct,
        root: temp.path().into(),
        query: "ext:rs content:\"fn main\" OR type:pdf NOT name:draft".into(),
    };
    let result = scout_fs::list(&place, true, Sort::Name, false, &Cancel::default(), None).unwrap();
    assert_eq!(
        result
            .entries
            .iter()
            .map(|entry| entry.name.to_string_lossy())
            .collect::<Vec<_>>(),
        ["a report.pdf", "example.rs"]
    );
}

#[test]
fn rename_and_tags_undo_then_redo() {
    let temp = tempfile::tempdir().unwrap();
    let file = temp.path().join("a.txt");
    fs::write(&file, b"x").unwrap();
    let cancel = Cancel::default();
    let renamed = operations::execute(
        Operation::Rename {
            source: file.clone(),
            name: "b.txt".into(),
        },
        &cancel,
        |_| {},
    );
    let target = temp.path().join("b.txt");
    assert!(target.exists());
    let undone = operations::execute(
        Operation::History {
            steps: renamed.undo,
            redo: false,
        },
        &cancel,
        |_| {},
    );
    assert!(file.exists() && !target.exists(), "{:?}", undone.errors);
    assert_eq!(undone.relocations, vec![(target.clone(), file.clone())]);
    operations::execute(
        Operation::History {
            steps: undone.undo,
            redo: true,
        },
        &cancel,
        |_| {},
    );
    assert!(target.exists() && !file.exists());

    let db = temp.path().join("tags.sqlite");
    let tagged = operations::execute(
        Operation::Tags {
            paths: vec![target.clone()],
            db: db.clone(),
            tag: "rouge".into(),
            set: true,
        },
        &cancel,
        |_| {},
    );
    let store = crate::metadata::Store::open(&db, false).unwrap();
    assert_eq!(store.get(&target).unwrap(), vec!["rouge".to_string()]);
    operations::execute(
        Operation::History {
            steps: tagged.undo,
            redo: false,
        },
        &cancel,
        |_| {},
    );
    assert!(store.get(&target).unwrap().is_empty());
}

#[test]
fn copy_preserves_symlinks_and_never_overwrites() {
    let temp = tempfile::tempdir().unwrap();
    let source = temp.path().join("source");
    let destination = temp.path().join("output");
    fs::create_dir(&source).unwrap();
    fs::create_dir(&destination).unwrap();
    let raw = OsString::from_vec(b"n\xff x.txt".to_vec());
    let file = source.join(&raw);
    fs::write(&file, b"source").unwrap();
    fs::write(destination.join(&raw), b"existing").unwrap();
    let operation = |collision| Operation::Transfer {
        sources: vec![file.clone()],
        destination: destination.clone(),
        cut: false,
        collision,
    };
    let cancel = Cancel::default();
    let stopped = operations::execute(operation(Collision::Stop), &cancel, |_| {});
    assert_eq!(stopped.completed, 0);
    assert_eq!(stopped.errors.len(), 1);
    let result = operations::execute(operation(Collision::KeepBoth), &cancel, |_| {});
    assert_eq!(result.completed, 1, "{:?}", result.errors);
    assert_eq!(fs::read(destination.join(&raw)).unwrap(), b"existing");
    let kept = destination.join(OsString::from_vec(b"n\xff x (1).txt".to_vec()));
    assert_eq!(fs::read(&kept).unwrap(), b"source");
    // Annulée, la copie va à la corbeille ; rétablie, elle en revient ;
    // annulée de nouveau, elle y retourne (MLG-602).
    let undone = operations::execute(
        Operation::History {
            steps: result.undo,
            redo: false,
        },
        &cancel,
        |_| {},
    );
    assert_eq!(undone.completed, 1, "{:?}", undone.errors);
    assert!(!kept.exists());
    assert_eq!(undone.history, Some(false));
    assert!(matches!(
        undone.undo.as_slice(),
        [operations::Step::Trashed { .. }]
    ));
    let redone = operations::execute(
        Operation::History {
            steps: undone.undo,
            redo: true,
        },
        &cancel,
        |_| {},
    );
    assert_eq!(redone.completed, 1, "{:?}", redone.errors);
    assert_eq!(fs::read(&kept).unwrap(), b"source");
    let again = operations::execute(
        Operation::History {
            steps: redone.undo,
            redo: false,
        },
        &cancel,
        |_| {},
    );
    assert!(!kept.exists());
    // Ce que le test a mis à la corbeille du volume n'y reste pas.
    for step in again.undo {
        if let operations::Step::Trashed { item, .. } = step {
            let _ = trash::os_limited::purge_all([item]);
        }
    }
    let link = source.join("link");
    symlink("../never-resolve", &link).unwrap();
    let copy = operations::execute(
        Operation::Transfer {
            sources: vec![link],
            destination: destination.clone(),
            cut: false,
            collision: Collision::Stop,
        },
        &cancel,
        |_| {},
    );
    assert_eq!(copy.completed, 1, "{:?}", copy.errors);
    assert_eq!(
        fs::read_link(destination.join("link")).unwrap(),
        Path::new("../never-resolve")
    );
}

#[test]
fn cancel_and_source_inside_destination_are_safe() {
    let temp = tempfile::tempdir().unwrap();
    let source = temp.path().join("root");
    let nested = source.join("nested");
    fs::create_dir_all(&nested).unwrap();
    let cancel = Cancel::default();
    let forbidden = operations::execute(
        Operation::Transfer {
            sources: vec![source],
            destination: nested.clone(),
            cut: false,
            collision: Collision::KeepBoth,
        },
        &cancel,
        |_| {},
    );
    assert_eq!(forbidden.errors.len(), 1);
    assert_eq!(fs::read_dir(&nested).unwrap().count(), 0);
    let source = temp.path().join("file");
    fs::write(&source, "content").unwrap();
    cancel.store(true, Ordering::Relaxed);
    let outcome = operations::execute(
        Operation::Transfer {
            sources: vec![source],
            destination: nested.clone(),
            cut: false,
            collision: Collision::Stop,
        },
        &cancel,
        |_| {},
    );
    assert!(outcome.cancelled);
    assert_eq!(fs::read_dir(nested).unwrap().count(), 0);
}

#[test]
fn restore_respects_a_new_file_with_the_same_name() {
    let temp = tempfile::tempdir().unwrap();
    let stored = temp.path().join("files");
    let info = temp.path().join("info");
    fs::create_dir(&stored).unwrap();
    fs::create_dir(&info).unwrap();
    let item_path = info.join("name.trashinfo");
    fs::write(&item_path, "[Trash Info]").unwrap();
    fs::write(stored.join("name"), "from trash").unwrap();
    let original = temp.path().join("name");
    fs::write(&original, "new file").unwrap();
    let item = trash::TrashItem {
        id: item_path.clone().into_os_string(),
        name: "name".into(),
        original_parent: temp.path().into(),
        time_deleted: 0,
    };
    let cancel = Cancel::default();
    let outcome = operations::execute(Operation::Restore(vec![item.clone()]), &cancel, |_| {});
    assert_eq!(outcome.completed, 0);
    assert_eq!(fs::read_to_string(&original).unwrap(), "new file");
    assert!(item_path.exists());
    fs::remove_file(&original).unwrap();
    let outcome = operations::execute(Operation::Restore(vec![item]), &cancel, |_| {});
    assert_eq!(outcome.completed, 1);
    assert_eq!(fs::read_to_string(original).unwrap(), "from trash");
    assert!(!item_path.exists());
}

#[test]
fn empty_trash_only_deletes_unchanged_items_from_its_snapshot() {
    let temp = tempfile::tempdir().unwrap();
    let stored = temp.path().join("files");
    let info = temp.path().join("info");
    fs::create_dir(&stored).unwrap();
    fs::create_dir(&info).unwrap();
    let outside = temp.path().join("outside");
    fs::create_dir(&outside).unwrap();
    fs::write(outside.join("keep"), "unchanged").unwrap();
    symlink(&outside, stored.join("link")).unwrap();
    fs::write(stored.join("stale"), "old").unwrap();
    let snapshot = ["link", "stale"]
        .into_iter()
        .map(|name| {
            let metadata = info.join(format!("{name}.trashinfo"));
            fs::write(&metadata, "[Trash Info]").unwrap();
            operations::TrashSnapshotItem::capture(trash::TrashItem {
                id: metadata.into_os_string(),
                name: name.into(),
                original_parent: temp.path().into(),
                time_deleted: 0,
            })
            .unwrap()
            .unwrap()
        })
        .collect();
    fs::write(stored.join("new"), "untouched").unwrap();
    fs::rename(stored.join("stale"), stored.join("previous")).unwrap();
    fs::write(stored.join("stale"), "replacement").unwrap();

    let outcome = operations::execute(Operation::EmptyTrash(snapshot), &Cancel::default(), |_| {});
    assert_eq!(outcome.completed, 1);
    assert_eq!(outcome.skipped, 1);
    assert!(outcome.undo.is_empty());
    assert!(outcome.errors.is_empty());
    assert!(!info.join("link.trashinfo").exists());
    assert!(stored.join("link").symlink_metadata().is_err());
    assert!(info.join("stale.trashinfo").exists());
    assert_eq!(
        fs::read_to_string(stored.join("stale")).unwrap(),
        "replacement"
    );
    assert_eq!(fs::read_to_string(stored.join("new")).unwrap(), "untouched");
    assert!(outside.join("keep").exists());
}

#[test]
fn preview_handles_corrupt_raster_and_never_reads_link_targets() {
    let temp = tempfile::tempdir().unwrap();
    let image = temp.path().join("broken.png");
    fs::write(&image, b"\x89PNG\r\n\x1a\n").unwrap();
    assert!(preview::load(&scout_fs::entry(image).unwrap(), 128, &Cancel::default()).is_err());
    let link = temp.path().join("broken-link");
    symlink("/dev/zero", &link).unwrap();
    assert!(matches!(
        preview::load(&scout_fs::entry(link).unwrap(), 128, &Cancel::default()),
        Ok(preview::Preview::Link(_))
    ));
}

#[test]
#[ignore = "100,000 filesystem entries; run explicitly to measure the listing"]
fn scan_100k() {
    let temp = tempfile::tempdir().unwrap();
    for index in 0..100_000 {
        fs::File::create(temp.path().join(format!("file-{index}.txt"))).unwrap();
    }
    let start = Instant::now();
    let entries = scan(temp.path());
    eprintln!(
        "100,000 entries enumerated, inspected and sorted in {:?}",
        start.elapsed()
    );
    assert_eq!(entries.len(), 100_000);
    assert_eq!(entries.last().unwrap().name, "file-99999.txt");
}

#[test]
fn tags_roundtrip_and_follow_renamed_symlinks() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("folder");
    fs::create_dir(&root).unwrap();
    let target = root.join("report.txt");
    fs::write(&target, "data").unwrap();
    let link = root.join("report-link.txt");
    symlink("report.txt", &link).unwrap();
    let db = temp.path().join("tags.sqlite");
    let tag = crate::metadata::Tag::new("Work".into(), 0);
    let mut store = crate::metadata::Store::open(&db, true).unwrap();
    store
        .toggle(&[target, link.clone()], &tag.id, true)
        .unwrap();
    assert_eq!(store.get(&link).unwrap(), vec![tag.id.clone()]);
    let renamed = root.join("renamed.txt");
    fs::rename(&link, &renamed).unwrap();
    store.relocate(&link, &renamed).unwrap();
    assert_eq!(store.get(&renamed).unwrap(), vec![tag.id.clone()]);
    let context = scout_fs::TagSearch {
        db,
        tags: vec![tag],
    };
    let place = Place::Search {
        backend: crate::plugins::SearchBackend::Direct,
        root,
        query: "tag:work".into(),
    };
    let tagged = scout_fs::list(
        &place,
        false,
        Sort::Name,
        false,
        &Cancel::default(),
        Some(&context),
    )
    .unwrap();
    assert_eq!(tagged.entries.len(), 2);
}

#[test]
fn tag_search_reads_the_register_after_one_scan() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("home");
    fs::create_dir_all(root.join("deep/er")).unwrap();
    let first = root.join("deep/er/first.txt");
    let second = root.join("second.txt");
    let outsider = root.join("outsider.txt");
    for path in [&first, &second, &outsider] {
        fs::write(path, "data").unwrap();
    }
    let db = temp.path().join("tags.sqlite");
    let tag = crate::metadata::Tag::new("Work".into(), 0);
    let store = crate::metadata::Store::open(&db, true).unwrap();
    store
        .toggle(std::slice::from_ref(&first), &tag.id, true)
        .unwrap();
    let context = scout_fs::TagSearch {
        db: db.clone(),
        tags: vec![tag.clone()],
    };
    let place = Place::Search {
        backend: crate::plugins::SearchBackend::Direct,
        root: root.clone(),
        query: "tag:work".into(),
    };
    let names = || {
        let mut names: Vec<_> = scout_fs::list(
            &place,
            false,
            Sort::Name,
            false,
            &Cancel::default(),
            Some(&context),
        )
        .unwrap()
        .entries
        .into_iter()
        .map(|entry| entry.name.to_string_lossy().into_owned())
        .collect();
        names.sort();
        names
    };
    // Premier passage : parcours du disque, la racine est notée.
    assert_eq!(names(), ["first.txt"]);
    assert!(
        crate::metadata::Store::open(&db, false)
            .unwrap()
            .tagged_under(&root.canonicalize().unwrap())
            .is_some()
    );
    // Un tag posé par HyprFiles entre au registre ; un attribut écrit par un
    // autre outil n'y est pas : la preuve que le disque n'est plus parcouru.
    store
        .toggle(std::slice::from_ref(&second), &tag.id, true)
        .unwrap();
    let raw = format!("[\"{}\"]", tag.id);
    let foreign = rustix::fs::lsetxattr(
        &outsider,
        "user.hyprfiles.tags",
        raw.as_bytes(),
        rustix::fs::XattrFlags::empty(),
    )
    .is_ok();
    assert_eq!(names(), ["first.txt", "second.txt"]);
    // Un fichier disparu sort du registre ; un tag retiré aussi.
    fs::remove_file(&first).unwrap();
    store
        .toggle(std::slice::from_ref(&second), &tag.id, false)
        .unwrap();
    assert!(names().is_empty());
    let _ = foreign;
}

#[test]
fn cross_volume_move_preserves_contents_and_xattrs() {
    use std::os::unix::fs::MetadataExt;
    let origin = tempfile::tempdir().unwrap();
    let destination = tempfile::tempdir_in(env!("CARGO_MANIFEST_DIR")).unwrap();
    if origin.path().metadata().unwrap().dev() == destination.path().metadata().unwrap().dev() {
        eprintln!("Cross-volume check requires TMPDIR on a separate file system");
        return;
    }
    let path = origin.path().join("cross volume.txt");
    fs::write(&path, "content before moving").unwrap();
    let has_xattrs = rustix::fs::setxattr(
        &path,
        "user.scout-test",
        b"metadata",
        rustix::fs::XattrFlags::empty(),
    )
    .is_ok();
    let outcome = operations::execute(
        Operation::Transfer {
            sources: vec![path.clone()],
            destination: destination.path().into(),
            cut: true,
            collision: Collision::Stop,
        },
        &Cancel::default(),
        |_| {},
    );
    assert_eq!(outcome.completed, 1, "{:?}", outcome.errors);
    assert!(!path.exists());
    let target = destination.path().join("cross volume.txt");
    assert_eq!(
        fs::read_to_string(&target).unwrap(),
        "content before moving"
    );
    if has_xattrs {
        let mut data = [0; 32];
        let length = rustix::fs::getxattr(&target, "user.scout-test", &mut data).unwrap();
        assert_eq!(&data[..length], b"metadata");
    }
}

/// Un dossier de départ et un d'arrivée sur deux systèmes de fichiers.
fn two_volumes() -> Option<(tempfile::TempDir, tempfile::TempDir)> {
    use std::os::unix::fs::MetadataExt;
    let destination = tempfile::tempdir_in(env!("CARGO_MANIFEST_DIR")).unwrap();
    let volume = destination.path().metadata().unwrap().dev();
    let origin = [std::env::temp_dir(), "/dev/shm".into()]
        .iter()
        .filter_map(|root| tempfile::tempdir_in(root).ok())
        .find(|dir| dir.path().metadata().is_ok_and(|meta| meta.dev() != volume));
    if origin.is_none() {
        eprintln!("Cross-volume check requires a second file system");
    }
    Some((origin?, destination))
}

fn cut_to(source: &Path, destination: &Path, collision: Collision) -> operations::Outcome {
    operations::execute(
        Operation::Transfer {
            sources: vec![source.into()],
            destination: destination.into(),
            cut: true,
            collision,
        },
        &Cancel::default(),
        |_| {},
    )
}

#[test]
fn cross_volume_folder_move_keeps_the_whole_tree() {
    use std::os::unix::fs::{MetadataExt, PermissionsExt};
    let Some((origin, destination)) = two_volumes() else {
        return;
    };
    let source = origin.path().join("machines");
    fs::create_dir_all(source.join("disques/vide")).unwrap();
    fs::write(source.join("notes.txt"), "à garder").unwrap();
    let disk = source.join("disques/disque.img");
    let file = fs::File::create(&disk).unwrap();
    // Fichier creux, comme l'image d'un disque.
    file.set_len(64 << 20).unwrap();
    drop(file);
    fs::set_permissions(&disk, fs::Permissions::from_mode(0o600)).unwrap();
    std::os::unix::fs::symlink("disques/disque.img", source.join("lien")).unwrap();
    std::os::unix::fs::symlink("nulle-part", source.join("lien mort")).unwrap();
    let before = disk.metadata().unwrap();

    let outcome = cut_to(&source, destination.path(), Collision::Stop);

    assert_eq!(outcome.completed, 1, "{:?}", outcome.errors);
    let target = destination.path().join("machines");
    assert_eq!(outcome.relocations, vec![(source.clone(), target.clone())]);
    assert!(outcome.undo.is_empty());
    // Ni source, ni dossier de préparation, d'un côté comme de l'autre.
    assert_eq!(fs::read_dir(origin.path()).unwrap().count(), 0);
    assert_eq!(fs::read_dir(destination.path()).unwrap().count(), 1);
    assert_eq!(
        fs::read_to_string(target.join("notes.txt")).unwrap(),
        "à garder"
    );
    assert!(target.join("disques/vide").is_dir());
    let after = target.join("disques/disque.img").metadata().unwrap();
    assert_eq!(
        (after.len(), after.mode(), after.mtime_nsec()),
        (before.len(), before.mode(), before.mtime_nsec())
    );
    assert!(after.blocks() * 512 < after.len(), "le fichier reste creux");
    assert_eq!(
        fs::read_link(target.join("lien mort")).unwrap(),
        Path::new("nulle-part")
    );
}

/// Ce qui ne pourra pas être lu ou retiré se dit avant de copier, et
/// l'administrateur peut reprendre.
#[test]
fn cross_volume_folder_move_refuses_before_copying() {
    use std::os::unix::fs::PermissionsExt;
    if rustix::process::geteuid().is_root() {
        return;
    }
    let Some((origin, destination)) = two_volumes() else {
        return;
    };
    let source = origin.path().join("machines");
    fs::create_dir_all(source.join("fermé")).unwrap();
    fs::write(source.join("fermé/a.txt"), "a").unwrap();
    for (path, mode) in [("fermé/a.txt", 0o000), ("fermé", 0o555)] {
        let path = source.join(path);
        let usual = path.metadata().unwrap().permissions();
        fs::set_permissions(&path, fs::Permissions::from_mode(mode)).unwrap();
        let outcome = cut_to(&source, destination.path(), Collision::Stop);
        fs::set_permissions(&path, usual).unwrap();
        assert!(outcome.denied, "{:?}", outcome.errors);
        assert!(outcome.errors[0].contains("fermé"), "{:?}", outcome.errors);
        assert_eq!(fs::read_dir(destination.path()).unwrap().count(), 0);
        assert_eq!(fs::read_to_string(source.join("fermé/a.txt")).unwrap(), "a");
    }
}

#[test]
fn cross_volume_folder_move_respects_collisions() {
    let Some((origin, destination)) = two_volumes() else {
        return;
    };
    let source = origin.path().join("machines");
    fs::create_dir(&source).unwrap();
    fs::write(source.join("a.txt"), "nouveau").unwrap();
    let taken = destination.path().join("machines");
    fs::create_dir(&taken).unwrap();
    fs::write(taken.join("a.txt"), "ancien").unwrap();

    let stopped = cut_to(&source, destination.path(), Collision::Stop);
    assert_eq!((stopped.completed, stopped.errors.len()), (0, 1));
    let skipped = cut_to(&source, destination.path(), Collision::Skip);
    assert_eq!(skipped.skipped, 1);
    assert!(source.join("a.txt").exists());

    let kept = cut_to(&source, destination.path(), Collision::KeepBoth);
    assert_eq!(kept.completed, 1, "{:?}", kept.errors);
    assert!(!source.exists());
    let read = |name: &str| fs::read_to_string(destination.path().join(name)).unwrap();
    assert_eq!(read("machines/a.txt"), "ancien");
    assert_eq!(read("machines (1)/a.txt"), "nouveau");
}

#[test]
fn pdf_provider_renders_a_local_page_when_available() {
    use std::{
        io::Write,
        process::{Command, Stdio},
    };
    if !["pdftoppm", "prlimit"].iter().all(|program| {
        Command::new(program)
            .arg(if *program == "pdftoppm" {
                "-v"
            } else {
                "--version"
            })
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .is_ok_and(|status| status.success())
    }) {
        return;
    }
    let mut pdf: Vec<u8> = b"%PDF-1.4\n".to_vec();
    let stream = "0 0 1 rg 25 25 180 125 re f\n";
    let objects = [
        "<< /Type /Catalog /Pages 2 0 R >>".into(),
        "<< /Type /Pages /Count 1 /Kids [3 0 R] >>".into(),
        "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 240 180] /Contents 4 0 R >>".into(),
        format!("<< /Length {} >>\nstream\n{stream}endstream", stream.len()),
    ];
    let mut offsets = Vec::new();
    for (index, object) in objects.into_iter().enumerate() {
        offsets.push(pdf.len());
        writeln!(&mut pdf, "{} 0 obj\n{object}\nendobj", index + 1).unwrap();
    }
    let xref = pdf.len();
    writeln!(&mut pdf, "xref\n0 5\n0000000000 65535 f ").unwrap();
    for offset in offsets {
        writeln!(&mut pdf, "{offset:010} 00000 n ").unwrap();
    }
    writeln!(
        &mut pdf,
        "trailer\n<< /Size 5 /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF"
    )
    .unwrap();
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("sample.pdf");
    fs::write(&path, pdf).unwrap();
    let preview = preview::load(&scout_fs::entry(path).unwrap(), 300, &Cancel::default());
    assert!(
        matches!(
            preview,
            Ok(preview::Preview::Image {
                dimensions: (300, 225),
                ..
            })
        ),
        "{preview:?}"
    );
}

#[test]
fn grid_handles_stale_offsets_when_switching_to_a_short_folder() {
    let range = crate::browser::grid_entries(5, 7, 112., 140_000., 600.);
    assert_eq!(range, 5..5);
    assert!([0; 5].get(range).unwrap().is_empty());
}

#[test]
fn search_plugins_keep_overrides_and_network_protocols_independent() {
    use crate::plugins::{Plugins, Protocol, SearchBackend};
    let plugins = Plugins::default();
    // L'index d'abord ; un ancien réglage « search: direct » n'était qu'un
    // défaut écrit d'office.
    assert_eq!(
        plugins.backend("invoice"),
        (SearchBackend::Indexed, "invoice")
    );
    let old: Plugins = serde_json::from_str(r#"{"search":"direct"}"#).unwrap();
    assert_eq!(old.engine(), SearchBackend::Indexed);
    let chosen: Plugins = serde_json::from_str(r#"{"search_engine":"direct"}"#).unwrap();
    assert_eq!(chosen.engine(), SearchBackend::Direct);
    assert_eq!(
        plugins.backend(":f invoice"),
        (SearchBackend::Indexed, "invoice")
    );
    assert_eq!(
        plugins.backend(":fichiers invoice"),
        (SearchBackend::Indexed, "invoice")
    );
    assert_eq!(
        plugins.backend(":folder"),
        (SearchBackend::Indexed, ":folder")
    );
    let plugins = Plugins {
        search: SearchBackend::Indexed,
        network: vec![Protocol::Nfs],
        ..plugins
    };
    assert_eq!(
        plugins.backend("invoice"),
        (SearchBackend::Indexed, "invoice")
    );
    assert_eq!(
        plugins.backend(":local invoice"),
        (SearchBackend::Direct, "invoice")
    );
    let saved: Plugins = serde_json::from_str(&serde_json::to_string(&plugins).unwrap()).unwrap();
    assert_eq!(saved.network, [Protocol::Nfs]);
}

#[test]
fn network_validates_protocol_and_excludes_passwords_from_uris() {
    use crate::{network::Server, plugins::Protocol};
    for protocol in Protocol::ALL {
        assert_eq!(
            Server::parse(protocol, protocol.example())
                .unwrap()
                .protocol,
            protocol
        );
    }
    let uri = Server::parse(
        Protocol::WebDav,
        "davs://user@[::1]:8443/Documents and notes",
    )
    .unwrap();
    assert_eq!(uri.uri, "davs://user@[::1]:8443/Documents%20and%20notes");
    for uri in [
        "smb://user:secret@localhost/share",
        "smb://-x/share",
        "smb://example.org:0/share",
        "smb://localhost/%0Ashare",
        "smb://localhost/%gg",
        "davs://localhost/",
    ] {
        assert!(Server::parse(Protocol::Smb, uri).is_err(), "{uri}");
    }
}

#[test]
fn saved_connections_roundtrip_and_update_without_storing_passwords() {
    use crate::{
        network::{NetworkForm, SavedConnection},
        plugins::{Plugins, Protocol},
    };

    let profile = SavedConnection {
        protocol: Protocol::Smb,
        uri: "smb://alice@nas.local/Team%20Files".into(),
        domain: "OFFICE".into(),
        anonymous: false,
        password_saved: true,
    };
    assert_eq!(profile.display_label(), "Team Files · nas.local");
    let mut plugins = Plugins::default();
    plugins.remember(profile.clone());
    plugins.remember(SavedConnection {
        domain: "PROJECTS".into(),
        ..profile
    });
    let json = serde_json::to_value(&plugins).unwrap();
    assert_eq!(json["connections"].as_array().unwrap().len(), 1);
    assert!(json["connections"][0].get("password").is_none());

    let restored: Plugins = serde_json::from_value(json).unwrap();
    let form = NetworkForm::saved(restored.connections[0].clone());
    assert_eq!(form.address, "smb://alice@nas.local/Team%20Files");
    assert_eq!(form.credentials.domain, "PROJECTS");
    assert!(form.credentials.password.get().is_empty());
    assert!(form.use_keyring && form.remember);

    let mut invalid = restored.connections[0].clone();
    invalid.uri = "smb://alice:password@nas.local/Team".into();
    assert!(!invalid.validate());
}

#[test]
fn smb_server_lists_mountable_shares_and_keeps_the_original_authority() {
    use crate::{
        network::{Server, parse_smb_shares},
        plugins::Protocol,
    };

    for address in ["smb://nas.local", "smb://nas.local/"] {
        let server = Server::parse(Protocol::Smb, address).unwrap();
        assert!(server.is_smb_root());
        assert_eq!(server.uri, "smb://nas.local/");
    }
    let server = Server::parse(Protocol::Smb, "smb://guest@[::1]:1445/").unwrap();
    let shares = parse_smb_shares(
        "Public\t0\t(mountable)\nÉquipe A\t0\t(mountable)\nPublic\t0\t(mountable)\nPrinter\t0\t(special)\n../private\t0\t(mountable)\n",
    );
    assert_eq!(shares, ["Public", "Équipe A"]);
    assert_eq!(
        server.smb_share_uri(&shares[1]).as_deref(),
        Some("smb://guest@[::1]:1445/%C3%89quipe%20A")
    );
    assert!(server.smb_share_uri("../private").is_none());
    assert!(
        !Server::parse(Protocol::Smb, "smb://nas.local/Public")
            .unwrap()
            .is_smb_root()
    );
    assert!(Server::parse(Protocol::Nfs, "nfs://nas.local/").is_err());
}

#[tokio::test]
async fn gio_auth_answers_pipe_prompts_without_requiring_echo() {
    use crate::backend::{self, Answers, Password};
    let mut command = tokio::process::Command::new("sh");
    command.args([
        "-c",
        r#"
        printf 'User [guest]: '
        IFS= read -r user || exit 2
        printf 'Domain [WORKGROUP]: '
        IFS= read -r domain || exit 3
        printf 'Password: '
        IFS= read -r password || exit 4
        test "$user" = test-user && test "$domain" = TEST && test "$password" = test-value
    "#,
    ]);
    let output = backend::run(
        command,
        3,
        1000,
        Some(Answers {
            user: Some("test-user".into()),
            domain: "TEST".into(),
            password: Password::new("test-value".into()),
        }),
    )
    .await
    .unwrap();
    assert!(output.status.success());
    assert!(!String::from_utf8_lossy(&output.stdout).contains("test-value"));
}

#[tokio::test]
async fn query_index_uses_reply_metadata_and_filters_to_the_current_folder() {
    use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
    let temp = tempfile::tempdir().unwrap();
    let current = temp.path().join("current");
    fs::create_dir(&current).unwrap();
    let expected = current.join("match.rs");
    let hidden = current.join(".match.rs");
    let outside = temp.path().join("match.rs");
    for path in [&expected, &hidden, &outside] {
        fs::write(path, "").unwrap();
    }
    let socket = temp.path().join("index.sock");
    let server = tokio::net::UnixListener::bind(&socket).unwrap();
    let hits = [&expected, &hidden, &outside]
        .into_iter()
        .map(|path| serde_json::json!({"path": path}))
        .collect::<Vec<_>>();
    let scope = current.clone();
    let reply = tokio::spawn(async move {
        for scanning in [None, Some(8)] {
            let (stream, _) = server.accept().await.unwrap();
            let mut stream = BufReader::new(stream);
            let mut line = String::new();
            stream.read_line(&mut line).await.unwrap();
            let request: serde_json::Value = serde_json::from_str(&line).unwrap();
            assert_eq!(request["cmd"], "Query");
            assert_eq!(request["arg"]["q"], "match");
            assert_eq!(request["arg"]["root"], scope.to_str().unwrap());
            let reply = serde_json::json!({"rep": "Hits", "data": {"hits": hits, "loading": false, "scanning": scanning, "total": 5000}});
            stream
                .write_all(format!("{reply}\n").as_bytes())
                .await
                .unwrap();
        }
    });
    let result = crate::plugins::query_index("match", Some(&socket), &current)
        .await
        .unwrap();
    assert!(!result.partial);
    let result = crate::plugins::query_index("match", Some(&socket), &current)
        .await
        .unwrap();
    let (listing, _) = scout_fs::split_index(
        result,
        &current,
        None,
        false,
        Sort::Name,
        false,
        &Cancel::default(),
    )
    .unwrap();
    assert!(listing.partial);
    assert_eq!(listing.entries.len(), 1);
    assert_eq!(listing.entries[0].path, expected);
    reply.await.unwrap();
}

#[test]
fn scout_reads_resolved_typography_and_validated_smartui_icons() {
    use kthemes::{
        ThemeClient,
        desktop::{self, Preferences},
    };
    let temp = tempfile::tempdir().unwrap();
    let desktop_file = temp.path().join("desktop.json");
    let palette_file = temp.path().join("palette.json");
    let apps = desktop::smartui_apps(temp.path());
    fs::create_dir_all(&apps).unwrap();
    fs::write(desktop::smartui_icon(&apps, "text-x-generic"),
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="40" height="40"><rect width="40" height="40" fill="red"/></svg>"#).unwrap();
    let desktop = Preferences {
        schema: desktop::SCHEMA,
        smartui: true,
        icon_theme: None,
        font: Some("Test Desk".into()),
        text_scale: 1.25,
        language: "fr".into(),
        terminal: vec!["kitty".into()],
        index_socket: None,
        icons_stamp: 0,
        smartui_pack: true,
        window_profile: None,
        reduced_motion: false,
    };
    fs::write(&desktop_file, serde_json::to_vec(&desktop).unwrap()).unwrap();
    fs::write(
        &palette_file,
        r#"{"schema":1,"pack":"test","variant":"dark","revision":4,"colors":{},
        "design":{"typography":{"family":"Pack font","body":16,"title":21,"weight":500}}}"#,
    )
    .unwrap();
    let scout = crate::desktop::snapshot(&desktop_file, &apps);
    assert!(scout.icon("text-x-generic").is_some());
    let palette = ThemeClient::from_path(palette_file).palette().unwrap();
    let design = crate::theme::Design::new(
        &config::Settings::default(),
        Some(&palette),
        scout.preferences.as_ref(),
    );
    assert_eq!(design.typography.body_size, 20.);
    assert_eq!(
        design.typography.body.family,
        iced::font::Family::Name("Test Desk")
    );
    assert_eq!(design.typography.body.weight, iced::font::Weight::Medium);
    fs::remove_file(desktop::smartui_icon(&apps, "text-x-generic")).unwrap();
    assert!(
        crate::desktop::snapshot(&desktop_file, &apps)
            .preferences
            .unwrap()
            .smartui
    );
}

/// MLG-463 : un classeur, un document, une page web, un son ou une vidéo
/// passent par la crate commune du Coup d'œil, jamais par le vidage
/// hexadécimal (le `plan_action.xlsx` signalé).
#[test]
fn preview_routes_office_web_and_media_to_the_common_crate() {
    use preview::{Common, common_kind};
    for name in [
        "plan_action.xlsx",
        "Rapport.docx",
        "budget.ods",
        "slides.pptx",
        "a.odt",
    ] {
        assert_eq!(common_kind(name), Some(Common::Office), "{name}");
    }
    assert_eq!(common_kind("index.html"), Some(Common::Web));
    assert_eq!(common_kind("Film.MKV"), Some(Common::Video));
    assert_eq!(common_kind("clip.mp4"), Some(Common::Video));
    assert_eq!(common_kind("voix.opus"), Some(Common::Audio));
    assert_eq!(common_kind("Île.GLB"), Some(Common::Model));
    // Lu comme du code par le Coup d'œil : reste du texte.
    assert_eq!(common_kind("main.ts"), None);
    for name in [
        "photo.png",
        "notes.txt",
        "rapport.pdf",
        "blob.bin",
        "sans-extension",
    ] {
        assert_eq!(common_kind(name), None, "{name}");
    }
}

/// MLG-463 : l'aperçu commun traduit pour HyprFiles ; un outil absent est
/// dit, jamais un échec muet.
#[test]
fn preview_translates_common_renderings() {
    use hyprdesk_preview::quicklook::{Kind as QlKind, MediaInfo};
    use hyprdesk_preview::rendu::{Aperçu, Corps, PageRendue, Pixels};
    use preview::{Common, Preview, from_common};
    let pixels = |w: u32, h: u32| Pixels::de(w, h, vec![255; (w * h * 4) as usize]);
    let base = |corps: Corps, note: Option<&str>| Aperçu {
        kind: QlKind::Office,
        size: None,
        modified: None,
        mime: None,
        corps,
        note: note.map(str::to_owned),
        media: None,
        page: None,
        onde: None,
        gardé: None,
    };
    // Trois pages rendues : la page demandée, bornée aux pages rendues.
    let pages = || Corps::Pages(vec![pixels(4, 6), pixels(5, 7), pixels(6, 8)]);
    match from_common(Common::Office, base(pages(), Some("3 pages sur 12")), 2) {
        Ok(Preview::Document {
            dimensions,
            page,
            pages,
            note,
            ..
        }) => {
            assert_eq!((dimensions, page, pages), ((5, 7), 2, 3));
            assert_eq!(note.as_deref(), Some("3 pages sur 12"));
        }
        other => panic!("{other:?}"),
    }
    assert!(matches!(
        from_common(Common::Office, base(pages(), None), 40),
        Ok(Preview::Document { page: 3, .. })
    ));
    // LibreOffice absent : la note qui le dit.
    let missing = "Aperçu du document indisponible : installer LibreOffice (soffice).";
    assert_eq!(
        from_common(Common::Office, base(Corps::Fiche, Some(missing)), 1).err(),
        Some(missing.to_owned())
    );
    // Une page web rendue, et sa source quand Firefox manque.
    let mut web = base(
        Corps::Texte {
            lignes: vec![vec![(
                hyprdesk_preview::quicklook::Tok::Plain,
                "<p>a</p>".into(),
            )]],
            suite: false,
        },
        None,
    );
    web.page = Some(PageRendue {
        image: pixels(8, 20),
        truncated: false,
    });
    assert!(matches!(
        from_common(Common::Web, web.clone(), 1),
        Ok(Preview::Web {
            image: Some((_, (8, 20))),
            ..
        })
    ));
    web.page = None;
    web.note = Some("installer Firefox".into());
    match from_common(Common::Web, web, 1) {
        Ok(Preview::Web {
            image: None,
            source,
            note,
        }) => {
            assert_eq!(source, "<p>a</p>");
            assert_eq!(note.as_deref(), Some("installer Firefox"));
        }
        other => panic!("{other:?}"),
    }
    // Un son sans pochette : sa forme d'onde et ce qu'en dit ffprobe.
    let mut son = base(Corps::Son(None), None);
    son.onde = Some(vec![0.2, 0.9]);
    son.media = Some(MediaInfo {
        duration: Some(std::time::Duration::from_secs(190)),
        title: Some("Marée basse".into()),
        artist: Some(" ".into()),
        ..Default::default()
    });
    match from_common(Common::Audio, son, 1) {
        Ok(Preview::Media {
            image: None,
            wave,
            facts,
            ..
        }) => {
            assert_eq!(wave, vec![0.2, 0.9]);
            assert_eq!(
                facts,
                vec![
                    ("Duration", "3:10".to_owned()),
                    ("Title", "Marée basse".to_owned())
                ]
            );
        }
        other => panic!("{other:?}"),
    }
    assert!(from_common(Common::Video, base(Corps::Absent, None), 1).is_err());
}

/// MLG-463 : un binaire inconnu montre sa fiche ; son début en
/// hexadécimal seulement sur demande (préférences).
#[test]
fn preview_hex_dump_only_on_request() {
    let temp = tempfile::tempdir().unwrap();
    let blob = temp.path().join("blob.bin");
    fs::write(&blob, b"\x7fELF\x02\x01\x01\x00\x00\x00\x00binary").unwrap();
    let entry = scout_fs::entry(blob).unwrap();
    assert!(matches!(
        preview::load_page(&entry, 128, 1, false, &Cancel::default()),
        Ok(preview::Preview::Details)
    ));
    assert!(matches!(
        preview::load_page(&entry, 128, 1, true, &Cancel::default()),
        Ok(preview::Preview::Hex { elf: true, .. })
    ));
    assert!(!config::Settings::default().preview_hex);
}

#[test]
fn transfers_report_bytes() {
    let root = tempfile::tempdir().unwrap();
    let source = root.path().join("source");
    std::fs::create_dir_all(source.join("sub")).unwrap();
    std::fs::write(source.join("a.bin"), vec![1; 300_000]).unwrap();
    std::fs::write(source.join("sub/b.bin"), vec![2; 200_000]).unwrap();
    let destination = root.path().join("destination");
    std::fs::create_dir(&destination).unwrap();
    let mut reports = Vec::new();
    let outcome = operations::execute(
        Operation::Transfer {
            sources: vec![source.clone()],
            destination: destination.clone(),
            cut: false,
            collision: Collision::Stop,
        },
        &Cancel::default(),
        |progress| reports.push(progress),
    );
    assert!(outcome.errors.is_empty(), "{:?}", outcome.errors);
    let last = *reports.last().unwrap();
    assert_eq!(last.total_bytes, 500_000);
    assert_eq!(last.bytes, 500_000);
    assert_eq!(last.items, 1);
    assert!(reports.iter().all(|p| p.bytes <= p.total_bytes));
    // Un déplacement sur le même volume renomme : rien à compter en octets.
    let mut reports = Vec::new();
    operations::execute(
        Operation::Transfer {
            sources: vec![destination.join("source")],
            destination: root.path().to_path_buf(),
            cut: true,
            collision: Collision::KeepBoth,
        },
        &Cancel::default(),
        |progress| reports.push(progress),
    );
    assert_eq!(reports.last().unwrap().total_bytes, 0);
}

/// Un fichier creux ne compte que pour ses données : c'est ce que le disque
/// lit et écrit.
#[test]
fn a_sparse_file_counts_for_its_data() {
    use std::os::unix::fs::{FileExt, MetadataExt};
    let root = tempfile::tempdir_in(env!("CARGO_MANIFEST_DIR")).unwrap();
    let source = root.path().join("disque.img");
    let file = std::fs::File::create(&source).unwrap();
    file.write_all_at(&vec![7; 1 << 20], 0).unwrap();
    file.set_len(256 << 20).unwrap();
    file.sync_all().unwrap();
    let used = file.metadata().unwrap().blocks() * 512;
    if used >= 256 << 20 {
        eprintln!("This file system has no sparse files");
        return;
    }
    let destination = root.path().join("destination");
    std::fs::create_dir(&destination).unwrap();
    let mut reports = Vec::new();
    operations::execute(
        Operation::Transfer {
            sources: vec![source],
            destination,
            cut: false,
            collision: Collision::Stop,
        },
        &Cancel::default(),
        |progress| reports.push(progress),
    );
    let last = reports.last().unwrap();
    assert_eq!((last.bytes, last.total_bytes), (used, used));
}

/// Vers un autre volume, la comparaison se voit et compte dans la barre.
/// Suspendue, elle n'avance plus et la source reste ; arrêtée pendant la
/// pause, rien n'est laissé à l'arrivée.
#[test]
fn a_cross_volume_move_pauses_resumes_and_stops() {
    use crate::operations::Phase;
    use std::sync::{
        Mutex,
        atomic::{AtomicUsize, Ordering},
    };
    for (phase, stop) in [
        (Phase::Copy, false),
        (Phase::Check, false),
        (Phase::Copy, true),
        (Phase::Check, true),
    ] {
        let Some((origin, destination)) = two_volumes() else {
            return;
        };
        let source = origin.path().join("machines");
        std::fs::create_dir(&source).unwrap();
        for index in 0..4 {
            std::fs::write(
                source.join(format!("{index}.img")),
                vec![index + 1; 4 << 20],
            )
            .unwrap();
        }
        let cancel = Cancel::default();
        let count = AtomicUsize::new(0);
        let reports = Mutex::new(Vec::new());
        let outcome = std::thread::scope(|scope| {
            let work = scope.spawn(|| {
                operations::execute(
                    Operation::Transfer {
                        sources: vec![source.clone()],
                        destination: destination.path().to_path_buf(),
                        cut: true,
                        collision: Collision::Stop,
                    },
                    &cancel,
                    |progress| {
                        let first = count.load(Ordering::SeqCst) == 0;
                        if first && progress.phase == phase {
                            cancel.pause(true);
                            count.fetch_add(1, Ordering::SeqCst);
                        }
                        reports.lock().unwrap().push(progress);
                    },
                )
            });
            while count.load(Ordering::SeqCst) == 0 {
                assert!(!work.is_finished());
                std::thread::sleep(Duration::from_millis(5));
            }
            std::thread::sleep(Duration::from_millis(150));
            let seen = reports.lock().unwrap().len();
            std::thread::sleep(Duration::from_millis(400));
            assert_eq!(reports.lock().unwrap().len(), seen, "{phase:?}");
            assert!(!work.is_finished());
            assert_eq!(std::fs::read_dir(&source).unwrap().count(), 4);
            assert!(!destination.path().join("machines").exists());
            if stop {
                cancel.store(true, Ordering::SeqCst);
            } else {
                cancel.pause(false);
            }
            work.join().unwrap()
        });
        let left = std::fs::read_dir(destination.path()).unwrap().count();
        assert_eq!(outcome.cancelled, stop, "{:?}", outcome.errors);
        assert_eq!(source.exists(), stop);
        assert_eq!(left, usize::from(!stop));
        if stop {
            assert_eq!(std::fs::read_dir(&source).unwrap().count(), 4);
            continue;
        }
        let reports = reports.into_inner().unwrap();
        let total = 16 << 20;
        assert!(reports.iter().any(|p| p.phase == Phase::Check));
        assert!(reports.iter().any(|p| p.phase == Phase::Finish));
        assert!(
            reports
                .windows(2)
                .all(|pair| pair[0].share() <= pair[1].share())
        );
        let last = reports.last().unwrap();
        assert_eq!((last.bytes, last.checked), (total, total));
        assert_eq!((last.total_bytes, last.total_checked), (total, total));
    }
}

/// Un outil lancé pour une opération (cp, 7z, tar) s'arrête vraiment
/// pendant la pause, puis repart.
#[test]
fn a_pause_holds_the_tool() {
    let root = tempfile::tempdir().unwrap();
    let log = root.path().join("log");
    let mut command = std::process::Command::new("sh");
    command
        .args(["-c", "while :; do echo x >> \"$0\"; sleep 0.01; done"])
        .arg(&log);
    let size = || std::fs::metadata(&log).map_or(0, |meta| meta.len());
    let wait = |more_than: u64| {
        let start = std::time::Instant::now();
        while size() <= more_than {
            assert!(start.elapsed().as_secs() < 10);
            std::thread::sleep(Duration::from_millis(5));
        }
    };
    let signal = Cancel::default();
    let mut tool = crate::archive::Tool::spawn(&mut command).unwrap();
    wait(0);
    signal.pause(true);
    assert!(tool.poll(&signal).unwrap().is_none());
    std::thread::sleep(Duration::from_millis(100));
    let held = size();
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(size(), held);
    signal.pause(false);
    assert!(tool.poll(&signal).unwrap().is_none());
    wait(held);
    // Arrêté en pleine pause.
    signal.pause(true);
    tool.poll(&signal).unwrap();
    signal.store(true, std::sync::atomic::Ordering::Relaxed);
    assert!(tool.poll(&signal).is_err());
    drop(tool);
    let stopped = size();
    std::thread::sleep(Duration::from_millis(100));
    assert_eq!(size(), stopped);
}

#[test]
fn lasso_finds_covered_items() {
    use crate::browser::{
        GRID_PADDING, LIST_PADDING, Layout, grid_columns, grid_pitch, lasso_hits, list_pitch,
    };
    use iced::Rectangle;
    // Grille : 800 px, icônes de 64 → colonnes et pas des vues.
    let (icon, text) = (64., 14.);
    let width = 800.;
    let columns = grid_columns(width, icon);
    let cell = (width - 2. * GRID_PADDING.0) / columns as f32;
    let pitch = grid_pitch(icon, text);
    let grid = Layout::Grid {
        icon_size: icon,
        text_size: text,
    };
    // Du milieu de la première case au milieu de la deuxième case de la
    // deuxième ligne.
    let area = Rectangle {
        x: GRID_PADDING.0 + cell * 0.5,
        y: GRID_PADDING.1 + pitch * 0.5,
        width: cell,
        height: pitch,
    };
    assert_eq!(
        lasso_hits(grid, 100, width, area),
        vec![0, 1, columns, columns + 1]
    );
    // Les cases au-delà du dernier élément ne comptent pas.
    assert_eq!(lasso_hits(grid, 1, width, area), vec![0]);
    // Dans l'espace entre deux icônes (bord de case) : rien, c'est du fond.
    let gap = Rectangle {
        x: GRID_PADDING.0 + cell - 2.,
        y: GRID_PADDING.1 + 5.,
        width: 4.,
        height: pitch * 2.,
    };
    if cell > icon + 44. {
        assert!(lasso_hits(grid, 100, width, gap).is_empty());
    }
    // Rectangle sous tout le contenu : rien.
    let below = Rectangle {
        y: GRID_PADDING.1 + pitch * 5.,
        ..area
    };
    assert!(lasso_hits(grid, columns, width, below).is_empty());
    // Liste : seules les lignes comptent.
    let row = list_pitch(21., text);
    let list = Layout::List {
        icon_size: 21.,
        text_size: text,
    };
    let area = Rectangle {
        x: 300.,
        y: LIST_PADDING.1 + row * 2.2,
        width: 5.,
        height: row * 1.5,
    };
    assert_eq!(lasso_hits(list, 10, width, area), vec![2, 3]);
    assert_eq!(lasso_hits(list, 3, width, area), vec![2]);
}

/// `kinesis-scout drop`, lancé par le bureau (MLG-515), avec les arguments
/// que construit `hyprdesk_files::bridge::drop_args`.
#[test]
fn drop_command_from_the_desktop() {
    use std::path::PathBuf;
    let roots = crate::config::Roots {
        home: PathBuf::from("/home/u"),
        config: PathBuf::from("/home/u/.config"),
        data: PathBuf::from("/home/u/.local/share/hyprfiles"),
        state: PathBuf::from("/home/u/.local/state/hyprfiles"),
    };
    let args = hyprdesk_files::bridge::drop_args(
        &[PathBuf::from("/home/u/Bureau/a b.txt")],
        hyprdesk_files::transfer::Keys {
            ctrl: true,
            shift: false,
        },
        Some("Documents · KFiles"),
    );
    let Ok(crate::cli::Cli::Run(crate::cli::Request::Drop {
        paths,
        window,
        keys,
    })) = crate::cli::parse(args, &roots)
    else {
        panic!("drop");
    };
    assert_eq!(paths, vec![PathBuf::from("/home/u/Bureau/a b.txt")]);
    assert_eq!(window.as_deref(), Some("Documents · KFiles"));
    assert!(keys.ctrl && !keys.shift);
    assert!(crate::cli::parse(vec!["drop".into()], &roots).is_err());
    assert!(crate::cli::parse(vec!["drop".into(), "--jump".into(), "/a".into()], &roots).is_err());
}

/// Relancer HyprFiles sur un autre espace (MLG-515, retour de session) : seules
/// ses fenêtres de l'espace affiché de l'écran actif comptent.
#[test]
fn windows_on_the_shown_workspace() {
    let monitors = serde_json::json!([
        { "name": "DP-1", "focused": false, "activeWorkspace": { "id": 4, "name": "4" },
          "specialWorkspace": { "name": "" } },
        { "name": "DP-2", "focused": true, "activeWorkspace": { "id": 7, "name": "7" },
          "specialWorkspace": { "id": -98, "name": "special:magic" } }
    ]);
    let clients = serde_json::json!([
        { "pid": 10, "title": "Home · KFiles", "workspace": { "id": 4, "name": "4" } },
        { "pid": 10, "title": "Docs · KFiles", "workspace": { "id": 7, "name": "7" } },
        { "pid": 10, "title": "Magic · KFiles", "workspace": { "name": "special:magic" } },
        { "pid": 11, "title": "Autre", "workspace": { "id": 7, "name": "7" } }
    ]);
    assert_eq!(
        crate::hyprland::titles_shown(&monitors, &clients, 10),
        ["Docs · KFiles", "Magic · KFiles"]
    );
    assert!(crate::hyprland::titles_shown(&monitors, &clients, 12).is_empty());
    assert!(crate::hyprland::titles_shown(&serde_json::json!([]), &clients, 10).is_empty());
}

/// HyprFiles déjà ouvert, demandé depuis le bureau : sa fenêtre passe devant,
/// la souris dessus.
#[test]
fn window_brought_to_front() {
    let clients = serde_json::json!([
        { "address": "0xa", "pid": 10, "title": "Home · KFiles", "focusHistoryID": 5,
          "at": [0, 0], "size": [800, 600] },
        { "address": "0xb", "pid": 10, "title": "Home · KFiles", "focusHistoryID": 2,
          "at": [1000, 100], "size": [800, 600] },
        { "address": "0xc", "pid": 11, "title": "Home · KFiles", "focusHistoryID": 0,
          "at": [0, 0], "size": [800, 600] }
    ]);
    let find = |title, pid| crate::hyprland::address_in(&clients, title, pid);
    assert_eq!(find("Home · KFiles", 10).as_deref(), Some("0xb"));
    assert_eq!(find("Docs · KFiles", 10), None);
    let warp = |x: i32, y: i32, address| {
        crate::hyprland::warp_target(&clients, &serde_json::json!({ "x": x, "y": y }), address)
    };
    assert_eq!(warp(80, 70, "0xb"), Some((1400, 400)));
    assert_eq!(warp(1000, 100, "0xb"), None);
    assert_eq!(warp(80, 70, "0xd"), None);
}

/// Glissé sorti de HyprFiles (MLG-561) : au-dessus d'une autre fenêtre
/// affichée, il devient un glissé Wayland ; au-dessus du bureau, non.
#[test]
fn drag_over_another_window() {
    let monitors = serde_json::json!([
        { "activeWorkspace": { "name": "1" }, "specialWorkspace": { "name": "" } },
        { "activeWorkspace": { "name": "2" }, "specialWorkspace": { "name": "" } }
    ]);
    let clients = serde_json::json!([
        { "address": "0xa", "pid": 10, "at": [100, 100], "size": [800, 600],
          "workspace": { "name": "1" }, "mapped": true, "hidden": false },
        { "address": "0xb", "pid": 20, "at": [1000, 100], "size": [800, 600],
          "workspace": { "name": "1" }, "mapped": true, "hidden": false },
        { "address": "0xc", "pid": 30, "at": [100, 800], "size": [400, 200],
          "workspace": { "name": "3" }, "mapped": true, "hidden": false }
    ]);
    let active = serde_json::json!({ "address": "0xa", "pid": 10, "at": [100, 100] });
    let layout = crate::hyprland::layout_from(&monitors, &clients, &active, 10).unwrap();
    // Sur Brave, à droite.
    assert!(layout.over_window(iced::Point::new(950., 50.)));
    // Sur le bureau, entre les deux.
    assert!(!layout.over_window(iced::Point::new(850., 50.)));
    // Sur une fenêtre d'un espace caché.
    assert!(!layout.over_window(iced::Point::new(50., 750.)));
    // Fenêtre active d'un autre processus : rien de sûr.
    assert!(crate::hyprland::layout_from(&monitors, &clients, &active, 11).is_none());
}

/// Mesure locale (MLG-560) : `SCOUT_TAG_BENCH=<dossier> cargo test -- --ignored tag_bench --nocapture`.
#[test]
#[ignore]
fn tag_bench() {
    let Some(root) = std::env::var_os("SCOUT_TAG_BENCH") else {
        return;
    };
    let temp = tempfile::tempdir().unwrap();
    let db = temp.path().join("tags.sqlite");
    let tag = crate::metadata::Tag::new("Work".into(), 0);
    crate::metadata::Store::open(&db, true).unwrap();
    let context = scout_fs::TagSearch {
        db,
        tags: vec![tag],
    };
    let place = Place::Search {
        backend: crate::plugins::SearchBackend::Direct,
        root: root.into(),
        query: "tag:work".into(),
    };
    for pass in ["first scan", "register"] {
        let start = std::time::Instant::now();
        let listing = scout_fs::list(
            &place,
            false,
            Sort::Name,
            false,
            &Cancel::default(),
            Some(&context),
        )
        .unwrap();
        eprintln!(
            "{pass}: {:?}, {} found, partial {}",
            start.elapsed(),
            listing.entries.len(),
            listing.partial
        );
    }
}

// MLG-564 : « Ouvrir avec », « Compresser… », « Extraire ici ».

fn desktop_app(id: &str, name: &str, exec: &str, mimes: &[&str]) -> crate::apps::DesktopApp {
    crate::apps::DesktopApp {
        id: id.into(),
        name: name.into(),
        exec: exec.into(),
        icon: Some("icon".into()),
        mime_types: mimes.iter().map(|m| m.to_string()).collect(),
        terminal: false,
        no_display: false,
        file: PathBuf::from(format!("/usr/share/applications/{id}.desktop")),
    }
}

#[test]
fn desktop_entries_parse_locale_hidden_and_other_desktops() {
    let file = Path::new("/x/a.desktop");
    let fr = ["fr_FR".to_string(), "fr".to_string()];
    let text = "[Desktop Entry]\nType=Application\nName=Viewer\nName[fr]=Visionneuse\n\
                Exec=sh -c \"echo %f\"\nMimeType=image/png;image/jpeg;\nIcon=viewer\n\
                [Desktop Action new]\nName=Other\nExec=nothing\n";
    let app = crate::apps::parse(text, "a", file, &fr, &[]).unwrap();
    assert_eq!(app.name, "Visionneuse");
    assert_eq!(app.mime_types, ["image/png", "image/jpeg"]);
    assert_eq!(
        crate::apps::parse(text, "a", file, &[], &[]).unwrap().name,
        "Viewer"
    );
    let hidden = text.replace("Icon=viewer", "Hidden=true");
    assert!(crate::apps::parse(&hidden, "a", file, &[], &[]).is_none());
    let gnome = text.replace("Icon=viewer", "OnlyShowIn=GNOME;");
    assert!(crate::apps::parse(&gnome, "a", file, &[], &["Hyprland".into()]).is_none());
    let missing = text.replace("Exec=sh", "Exec=no-such-program-mlg564");
    assert!(crate::apps::parse(&missing, "a", file, &[], &[]).is_none());
}

#[test]
fn exec_field_codes_expand_per_file_or_as_list() {
    let paths = [PathBuf::from("/tmp/a b.png"), PathBuf::from("/tmp/c.png")];
    let quoted = desktop_app("v", "V", "viewer --title \"%c here\" %f", &[]);
    assert_eq!(
        crate::apps::split_exec(&quoted.exec),
        ["viewer", "--title", "%c here", "%f"]
    );
    // %f : une commande par fichier.
    let runs = crate::apps::commands(&quoted, &paths);
    assert_eq!(runs.len(), 2);
    assert_eq!(
        runs[0],
        ["viewer", "--title", "V here", "/tmp/a b.png"].map(OsString::from)
    );
    // %U : une seule commande, des URI.
    let list = desktop_app("l", "L", "browser %U %i", &[]);
    let runs = crate::apps::commands(&list, &paths);
    assert_eq!(runs.len(), 1);
    assert_eq!(runs[0][1], OsString::from("file:///tmp/a%20b.png"));
    assert_eq!(&runs[0][3..], ["--icon", "icon"].map(OsString::from));
    // Sans code : les chemins à la fin.
    let bare = desktop_app("b", "B", "editor --new", &[]);
    assert_eq!(
        crate::apps::commands(&bare, &paths)[0],
        ["editor", "--new", "/tmp/a b.png", "/tmp/c.png"].map(OsString::from)
    );
}

#[test]
fn open_with_order_follows_mimeapps_then_declared_types() {
    let catalog = crate::apps::Catalog::with(
        vec![
            desktop_app("editor", "Editor", "editor %F", &["text/plain"]),
            desktop_app(
                "viewer",
                "Viewer",
                "viewer %F",
                &["image/png", "image/jpeg"],
            ),
            desktop_app("paint", "Paint", "paint %F", &["image/*"]),
            desktop_app("gone", "Gone", "gone %F", &["image/png"]),
        ],
        &[
            "[Added Associations]\nimage/png=gone.desktop;\n\n[Default Applications]\nimage/png=paint.desktop\n\n\
           [Removed Associations]\nimage/png=gone.desktop;\n",
        ],
    );
    let ids = |mimes: &[&str]| -> Vec<String> {
        let mimes: Vec<String> = mimes.iter().map(|m| m.to_string()).collect();
        catalog
            .for_mimes(&mimes)
            .into_iter()
            .map(|a| a.id.clone())
            .collect()
    };
    // Par défaut d'abord, même déclaré après Added ; retiré écarté ;
    // motif image/* retenu.
    assert_eq!(ids(&["image/png"]), ["paint", "viewer"]);
    assert_eq!(ids(&["image/png", "image/jpeg"]), ["paint", "viewer"]);
    // Un autre texte s'ouvre avec ce qui ouvre text/plain.
    assert_eq!(ids(&["text/x-rust"]), ["editor"]);
    assert!(ids(&["image/png", "text/plain"]).is_empty());
}

#[test]
fn double_click_opens_the_default_app_of_the_name_not_the_content() {
    // Base de types du poste sans .blend : rien à vérifier ici.
    if hyprdesk_files::icons::mime_type(Path::new("scene.blend")) != Some("application/x-blender") {
        return;
    }
    let catalog = crate::apps::Catalog::with(
        vec![
            desktop_app(
                "blender",
                "Blender",
                "blender %f",
                &["application/x-blender"],
            ),
            desktop_app("archives", "Archives", "archives %U", &["application/zstd"]),
            desktop_app(
                crate::desktop::APP_ID,
                "KFiles",
                "hyprfiles %U",
                &["text/plain"],
            ),
            desktop_app("editor", "Editor", "editor %F", &["text/plain"]),
        ],
        &[
            "[Default Applications]\ntext/plain=io.github.jacquesh82.HyprFiles.desktop;editor.desktop\n",
        ],
    );
    // Un .blend compressé commence par l'en-tête zstd : `file` y voit
    // application/zstd, le nom dit application/x-blender.
    let dir = tempfile::tempdir().unwrap();
    let scene = dir.path().join("scene.blend");
    std::fs::write(&scene, [0x28, 0xb5, 0x2f, 0xfd, 0, 0, 0, 0]).unwrap();
    let id = |path: &Path| crate::app::default_app(&catalog, path).map(|a| a.id.clone());
    assert_eq!(id(&scene).as_deref(), Some("blender"));
    // HyprFiles ne s'ouvre pas lui-même un fichier.
    assert_eq!(id(&dir.path().join("notes.txt")).as_deref(), Some("editor"));
    // Type sans application : repli sur xdg-open.
    assert_eq!(id(&dir.path().join("inconnu.zzqq")), None);
}

#[test]
fn set_default_rewrites_only_the_wanted_lines() {
    let before = "[Added Associations]\ntext/plain=vim.desktop;code.desktop;\n\n[Default Applications]\ntext/html=brave.desktop\n";
    let after = crate::apps::with_default(before, &["text/plain".into()], "code");
    assert!(after.contains("text/plain=code.desktop;vim.desktop;\n"));
    assert!(
        after.contains(
            "[Default Applications]\ntext/html=brave.desktop\ntext/plain=code.desktop;\n"
        )
    );
    let fresh = crate::apps::with_default("", &["image/png".into()], "viewer");
    assert_eq!(
        fresh,
        "[Default Applications]\nimage/png=viewer.desktop;\n\n[Added Associations]\nimage/png=viewer.desktop;\n"
    );
}

#[test]
fn archive_names_and_formats() {
    use crate::archive::{format_of, stem, with_format};
    assert_eq!(format_of("Photos.tar.gz"), Some(".tar.gz"));
    assert_eq!(format_of(".zip"), None);
    assert_eq!(with_format("Photos.tar.gz", ".7z"), "Photos.7z");
    assert_eq!(with_format("Photos", ".zip"), "Photos.zip");
    assert_eq!(stem("Backup.TAR.XZ"), Some("Backup"));
    assert_eq!(stem("notes.txt"), None);
    assert_eq!(
        crate::archive::suggested_name(&[PathBuf::from("/nowhere/photo.jpg")]),
        "photo.zip"
    );
}

#[test]
fn compress_then_extract_roundtrips_without_overwriting() {
    if crate::archive::writable().is_empty() {
        return;
    }
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    fs::create_dir(root.join("dir")).unwrap();
    fs::write(root.join("dir/inner.txt"), "inner").unwrap();
    fs::write(root.join("-dash.txt"), "dash").unwrap();
    fs::write(root.join("Archive.zip"), "taken").unwrap();
    let sources = vec![root.join("dir"), root.join("-dash.txt")];
    for format in crate::archive::writable() {
        let name = crate::archive::with_format("Archive", format);
        let outcome = operations::execute(
            Operation::Compress {
                sources: sources.clone(),
                archive: root.join(&name),
                password: None,
            },
            &Cancel::default(),
            |_| {},
        );
        assert!(outcome.errors.is_empty(), "{format}: {:?}", outcome.errors);
        // Le nom pris n'est pas écrasé.
        assert_eq!(
            fs::read_to_string(root.join("Archive.zip")).unwrap(),
            "taken"
        );
        let placed = if format == ".zip" {
            root.join("Archive (2).zip")
        } else {
            root.join(&name)
        };
        assert!(placed.is_file(), "{format}: {placed:?}");
        let out = tempfile::tempdir().unwrap();
        let copy = out.path().join(placed.file_name().unwrap());
        fs::copy(&placed, &copy).unwrap();
        let outcome = operations::execute(
            Operation::Extract {
                archives: vec![copy.clone()],
                password: None,
            },
            &Cancel::default(),
            |_| {},
        );
        assert!(outcome.errors.is_empty(), "{format}: {:?}", outcome.errors);
        // Deux éléments à la racine : un dossier au nom de l'archive.
        let folder = out
            .path()
            .join(crate::archive::stem(&copy.file_name().unwrap().to_string_lossy()).unwrap());
        assert_eq!(
            fs::read_to_string(folder.join("dir/inner.txt")).unwrap(),
            "inner",
            "{format}"
        );
        assert_eq!(
            fs::read_to_string(folder.join("-dash.txt")).unwrap(),
            "dash",
            "{format}"
        );
        // Rien ne traîne.
        let leftovers: Vec<_> = fs::read_dir(out.path())
            .unwrap()
            .flatten()
            .filter(|e| e.file_name().to_string_lossy().starts_with(".hyprfiles"))
            .collect();
        assert!(leftovers.is_empty(), "{format}");
        fs::remove_file(&placed).unwrap();
    }
    // Une seule entrée : posée telle quelle.
    let outcome = operations::execute(
        Operation::Compress {
            sources: vec![root.join("dir")],
            archive: root.join("solo.tar.gz"),
            password: None,
        },
        &Cancel::default(),
        |_| {},
    );
    assert!(outcome.errors.is_empty());
    let out = tempfile::tempdir().unwrap();
    fs::rename(root.join("solo.tar.gz"), out.path().join("solo.tar.gz")).unwrap();
    fs::create_dir(out.path().join("dir")).unwrap();
    operations::execute(
        Operation::Extract {
            archives: vec![out.path().join("solo.tar.gz")],
            password: None,
        },
        &Cancel::default(),
        |_| {},
    );
    assert_eq!(
        fs::read_to_string(out.path().join("dir (2)/inner.txt")).unwrap(),
        "inner"
    );
}

// MLG-586 : archives chiffrées.

#[test]
fn an_encrypted_archive_asks_for_its_password_then_opens() {
    use crate::backend::Password;
    if crate::archive::seven_zip().is_none() {
        return;
    }
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    fs::create_dir(root.join("dir")).unwrap();
    fs::write(root.join("dir/secret.txt"), "confidential payload").unwrap();
    fs::write(root.join("dir/-dash.txt"), "dash").unwrap();
    for format in [".zip", ".7z"] {
        let archive = root.join(format!("locked{format}"));
        let outcome = operations::execute(
            Operation::Compress {
                sources: vec![root.join("dir")],
                archive: archive.clone(),
                password: Some(Password::new("p4ss word".into())),
            },
            &Cancel::default(),
            |_| {},
        );
        assert!(outcome.errors.is_empty(), "{format}: {:?}", outcome.errors);
        // Le contenu n'est pas lisible dans l'archive (en zip, les noms le
        // restent ; en 7z, eux aussi sont chiffrés).
        let bytes = fs::read(&archive).unwrap();
        let has = |needle: &[u8]| bytes.windows(needle.len()).any(|w| w == needle);
        assert!(!has(b"confidential"), "{format}");
        if format == ".7z" {
            assert!(!has(b"secret.txt"), "noms chiffrés en 7z");
        }
        let extract = |password: Option<&str>| {
            operations::execute(
                Operation::Extract {
                    archives: vec![archive.clone()],
                    password: password.map(|p| Password::new(p.into())),
                },
                &Cancel::default(),
                |_| {},
            )
        };
        // Sans mot de passe : verrouillée, pas une erreur.
        let outcome = extract(None);
        assert_eq!(outcome.locked, vec![archive.clone()], "{format}");
        assert!(
            !outcome.wrong_password && outcome.errors.is_empty(),
            "{format}"
        );
        // Faux : encore verrouillée, et dit faux.
        let outcome = extract(Some("nope"));
        assert_eq!(outcome.locked, vec![archive.clone()], "{format}");
        assert!(outcome.wrong_password, "{format}");
        // Le bon : le dossier sort, intact ; rien de traînant.
        let outcome = extract(Some("p4ss word"));
        assert!(
            outcome.locked.is_empty() && outcome.errors.is_empty(),
            "{format}: {:?}",
            outcome.errors
        );
        let out = root.join("dir (2)");
        assert_eq!(
            fs::read_to_string(out.join("secret.txt")).unwrap(),
            "confidential payload"
        );
        assert_eq!(fs::read_to_string(out.join("-dash.txt")).unwrap(), "dash");
        fs::remove_dir_all(&out).unwrap();
    }
    let leftovers: Vec<_> = fs::read_dir(root)
        .unwrap()
        .filter_map(Result::ok)
        .filter(|e| e.file_name().to_string_lossy().starts_with(".hyprfiles"))
        .collect();
    assert!(leftovers.is_empty());
    // Un format sans chiffrement refuse le mot de passe.
    let outcome = operations::execute(
        Operation::Compress {
            sources: vec![root.join("dir")],
            archive: root.join("plain.tar.gz"),
            password: Some(Password::new("x".into())),
        },
        &Cancel::default(),
        |_| {},
    );
    assert_eq!(outcome.errors.len(), 1);
}

#[test]
fn the_archive_secret_needs_a_matching_password() {
    use crate::{backend::Password, browser::Secret};
    let mut secret = Secret::default();
    assert_eq!(secret.problem(), None);
    assert!(secret.password().is_none());
    secret.encrypt = true;
    assert_eq!(secret.problem(), Some("Enter a password"));
    secret.password = Password::new("a".into());
    secret.confirm = Password::new("b".into());
    assert_eq!(secret.problem(), Some("The passwords do not match"));
    secret.confirm = Password::new("a".into());
    assert_eq!(secret.problem(), None);
    assert_eq!(secret.password().unwrap().get(), "a");
}

#[test]
fn a_disabled_plugin_leaves_the_command_palette() {
    let lang = crate::locale::Lang::new(Some("en"));
    let mut plugins = crate::plugins::Plugins::default();
    let labels = |plugins: &crate::plugins::Plugins, query: &str| -> Vec<&'static str> {
        crate::app::palette_actions(lang, plugins, query)
            .into_iter()
            .map(|(label, _)| label)
            .collect()
    };
    assert!(labels(&plugins, "compress").contains(&"Compress…"));
    assert!(labels(&plugins, "extract").contains(&"Extract here"));
    plugins.archive = false;
    assert!(!labels(&plugins, "compress").contains(&"Compress…"));
    assert!(!labels(&plugins, "extract").contains(&"Extract here"));
    assert!(labels(&plugins, "terminal").contains(&"Open in terminal"));
    // Plugin Terminal coupé (MLG-593) : plus d'« Ouvrir dans un terminal ».
    plugins.terminal = false;
    assert!(!labels(&plugins, "terminal").contains(&"Open in terminal"));
}

#[test]
fn animated_gif_and_apng_play_their_frames() {
    use image::{Delay, Frame, RgbaImage, codecs::gif::GifEncoder};
    use std::time::Duration;
    let temp = tempfile::tempdir().unwrap();
    let gif = temp.path().join("anim.gif");
    {
        let mut encoder = GifEncoder::new(fs::File::create(&gif).unwrap());
        for shade in [0u8, 128, 255] {
            let image = RgbaImage::from_pixel(40, 30, image::Rgba([shade, 0, 0, 255]));
            encoder
                .encode_frame(Frame::from_parts(
                    image,
                    0,
                    0,
                    Delay::from_numer_denom_ms(50, 1),
                ))
                .unwrap();
        }
    }
    let entry = scout_fs::entry(gif).unwrap();
    let Ok(preview::Preview::Animation { frames, dimensions }) =
        preview::load_page(&entry, 1600, 1, false, &Cancel::default())
    else {
        panic!("pas d’animation");
    };
    assert_eq!(dimensions, (40, 30));
    assert_eq!(frames.frames.len(), 3);
    assert_eq!(frames.total, Duration::from_millis(150));
    assert_eq!(frames.tick(), Duration::from_millis(50));
    // La boucle : 160 ms tombe sur la première image.
    let first = format!("{:?}", frames.frames[0].0);
    assert_eq!(
        format!("{:?}", frames.at(Duration::from_millis(160))),
        first
    );
    assert_ne!(format!("{:?}", frames.at(Duration::from_millis(60))), first);
    // Une vignette reste fixe.
    assert!(matches!(
        preview::load(&entry, 128, &Cancel::default()),
        Ok(preview::Preview::Image { .. })
    ));
    // Un PNG fixe n'est pas une animation.
    let png = temp.path().join("fixe.png");
    RgbaImage::from_pixel(8, 8, image::Rgba([1, 2, 3, 255]))
        .save(&png)
        .unwrap();
    assert!(matches!(
        preview::load_page(
            &scout_fs::entry(png).unwrap(),
            1600,
            1,
            false,
            &Cancel::default()
        ),
        Ok(preview::Preview::Image { .. })
    ));
    // Un APNG fait par ffmpeg, s'il est là.
    let apng = temp.path().join("anim.png");
    let made = std::process::Command::new("ffmpeg")
        .args(["-loglevel", "error", "-f", "lavfi", "-i"])
        .arg("testsrc=duration=1:size=32x24:rate=5")
        .args(["-plays", "0", "-f", "apng"])
        .arg(&apng)
        .status()
        .is_ok_and(|status| status.success());
    if made {
        assert!(matches!(
            preview::load_page(
                &scout_fs::entry(apng).unwrap(),
                1600,
                1,
                false,
                &Cancel::default()
            ),
            Ok(preview::Preview::Animation { .. })
        ));
    }
}

/// Une vidéo montre une de ses images dans la grille, à la taille demandée ;
/// un son, un lien et un fichier illisible gardent leur icône.
#[test]
fn videos_have_thumbnails() {
    let temp = tempfile::tempdir().unwrap();
    let entry = |name: &str| {
        let path = temp.path().join(name);
        if !path.exists() {
            fs::write(&path, b"rien").unwrap();
        }
        scout_fs::entry(path).unwrap()
    };
    for name in ["a.mp4", "b.MKV", "c.webm", "d.avi", "e.m4v", "f.png"] {
        assert!(preview::has_thumbnail(&entry(name)), "{name}");
    }
    for name in ["a.mp3", "b.ts", "c.pdf", "d.txt"] {
        assert!(!preview::has_thumbnail(&entry(name)), "{name}");
    }
    let link = temp.path().join("lien.mp4");
    std::os::unix::fs::symlink(temp.path().join("a.mp4"), &link).unwrap();
    assert!(!preview::has_thumbnail(&scout_fs::entry(link).unwrap()));
    assert!(preview::thumbnail(&entry("a.mp4"), 128, &Cancel::default()).is_none());
    // Une vraie vidéo, si ffmpeg est là pour la faire.
    let video = temp.path().join("vraie.mp4");
    let made = std::process::Command::new("ffmpeg")
        .args(["-loglevel", "error", "-f", "lavfi", "-i"])
        .arg("testsrc=duration=1:size=640x360:rate=5")
        .arg(&video)
        .status()
        .is_ok_and(|status| status.success());
    if made {
        match preview::thumbnail(&entry("vraie.mp4"), 128, &Cancel::default()) {
            Some(iced::widget::image::Handle::Rgba { width, height, .. }) => {
                assert_eq!((width, height), (128, 72));
            }
            other => panic!("{other:?}"),
        }
    }
}

/// MLG-636 : une animation trop lourde est réduite, pas coupée ; toutes ses
/// images gardent la même taille, dans le budget.
#[test]
fn a_heavy_animation_shrinks_instead_of_being_cut() {
    use image::{Delay, Frame, RgbaImage};
    let frames = || {
        image::Frames::new(Box::new((0..20).map(|_| {
            Ok(Frame::from_parts(
                RgbaImage::new(960, 540),
                0,
                0,
                Delay::from_numer_denom_ms(50, 1),
            ))
        })))
    };
    let sizes = |budget| {
        preview::collect_frames(frames(), (960, 540), 1600, budget, &Cancel::default())
            .unwrap()
            .into_iter()
            .map(|(handle, _)| match handle {
                iced::widget::image::Handle::Rgba { width, height, .. } => (width, height),
                _ => panic!("trame non décodée"),
            })
            .collect::<Vec<_>>()
    };
    assert_eq!(sizes(usize::MAX / 8), vec![(960, 540); 20]);
    let full = 960 * 540 * 4;
    assert_eq!(sizes(full * 8), vec![(480, 270); 20], "réduite de moitié");
    // Déjà petite : coupée au budget.
    let small = sizes(full);
    assert_eq!(small, vec![(480, 270); 4]);
}

/// Une image d'animation trop grande arriverait en retard sur le GPU :
/// l'animation clignoterait.
#[test]
fn animation_frames_are_small_enough_to_be_drawn_at_once() {
    let frames = image::Frames::new(Box::new(
        (0..2).map(|_| Ok(image::Frame::new(image::RgbaImage::new(1920, 1080)))),
    ));
    let out = preview::collect_frames(
        frames,
        (1920, 1080),
        1600,
        usize::MAX / 8,
        &Cancel::default(),
    )
    .unwrap();
    assert_eq!(out.len(), 2);
    for (handle, _) in out {
        let iced::widget::image::Handle::Rgba { width, height, .. } = handle else {
            panic!("trame non décodée");
        };
        assert!(((width * height * 4) as usize) < crate::bands::SYNC_UPLOAD);
        assert!(width > 900, "{width} × {height}");
    }
}

/// « Toujours utiliser » l'emporte aussi sur le fichier propre au bureau,
/// lu avant `mimeapps.list` ; les autres types de ce fichier sont gardés.
#[test]
fn set_default_also_updates_the_desktop_file_that_wins() {
    let dir = tempfile::tempdir().unwrap();
    let own = dir.path().join("hyprdesk-mimeapps.list");
    fs::write(
        &own,
        "[Default Applications]\ninode/directory=files.desktop\nvideo/mp4=old.desktop\n",
    )
    .unwrap();
    let desktops = ["hyprdesk".to_owned(), "Hyprland".to_owned()];
    crate::apps::set_default_in(
        dir.path(),
        &desktops,
        &["video/mp4".into(), "image/png".into()],
        "vlc",
    )
    .unwrap();
    assert_eq!(
        fs::read_to_string(&own).unwrap(),
        "[Default Applications]\ninode/directory=files.desktop\nvideo/mp4=vlc.desktop;\n"
    );
    let common = fs::read_to_string(dir.path().join("mimeapps.list")).unwrap();
    assert!(common.contains("video/mp4=vlc.desktop;"));
    assert!(common.contains("image/png=vlc.desktop;"));
    assert!(!dir.path().join("hyprland-mimeapps.list").exists());
}

/// L'application en gras du menu est celle que lance le double clic, et il
/// n'y en a pas quand les types choisis n'ont pas la même.
#[test]
fn the_default_app_is_shared_by_every_selected_type() {
    let catalog = crate::apps::Catalog::with(
        vec![
            desktop_app("vlc", "VLC", "vlc %U", &["video/mp4", "audio/flac"]),
            desktop_app("mpv", "mpv", "mpv %U", &["video/mp4", "audio/flac"]),
            desktop_app(crate::desktop::APP_ID, "KFiles", "f %U", &["video/mp4"]),
        ],
        &[
            "[Default Applications]\nvideo/mp4=io.github.jacquesh82.HyprFiles.desktop;mpv.desktop\naudio/flac=vlc.desktop\n",
        ],
    );
    let default = |mimes: &[&str]| {
        let mimes: Vec<String> = mimes.iter().map(|m| (*m).into()).collect();
        catalog.default_for(&mimes).map(|app| app.id.clone())
    };
    assert_eq!(default(&["video/mp4"]).as_deref(), Some("mpv"));
    assert_eq!(default(&["audio/flac"]).as_deref(), Some("vlc"));
    assert_eq!(default(&["video/mp4", "audio/flac"]), None);
    assert_eq!(default(&[]), None);
}

// Recherche : l'index, puis le disque depuis l'ancien chemin.

fn found_names(listing: &scout_fs::Listing) -> Vec<String> {
    let mut names: Vec<_> = listing
        .entries
        .iter()
        .map(|entry| entry.path.to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

#[test]
fn live_search_climbs_from_the_old_path_and_stops_at_the_nearest_match() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().canonicalize().unwrap();
    for dir in ["work/old", "work/new/madison-images", "far/madison-images"] {
        fs::create_dir_all(root.join(dir)).unwrap();
    }
    let search = |stale: &[PathBuf], known: Vec<crate::model::Entry>| {
        scout_fs::search_from(
            &root,
            "madison-images",
            stale,
            known,
            false,
            &Cancel::default(),
        )
        .unwrap()
    };
    let near = root.join("work/new/madison-images");
    let far = root.join("far/madison-images");
    // `gone` n'existe plus : départ de `work/old`, trouvé un niveau plus haut.
    let stale = [root.join("work/old/gone/madison-images")];
    let listing = search(&stale, Vec::new());
    assert_eq!(found_names(&listing), [near.to_str().unwrap()]);
    assert!(listing.live && !listing.partial);
    // Le voisin déjà connu ne compte pas : la remontée va jusqu'à la racine.
    let known = vec![scout_fs::entry(near.clone()).unwrap()];
    let listing = search(&stale, known);
    assert_eq!(
        found_names(&listing),
        [far.to_str().unwrap(), near.to_str().unwrap()]
    );
    // Sans ancien chemin, ou hors de la racine : toute la racine, sans doublon.
    for stale in [&[][..], &[PathBuf::from("/nowhere/x")][..]] {
        assert_eq!(search(stale, Vec::new()).entries.len(), 2);
    }
}

#[tokio::test]
async fn search_shows_the_index_then_completes_it_from_the_disk() {
    use iced::futures::StreamExt;
    use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("home").canonicalize().unwrap_or_else(|_| {
        fs::create_dir_all(temp.path().join("home")).unwrap();
        temp.path().join("home").canonicalize().unwrap()
    });
    for dir in ["a", "b/moved"] {
        fs::create_dir_all(root.join(dir)).unwrap();
    }
    fs::write(root.join("a/report.txt"), "").unwrap();
    fs::write(root.join("b/moved/report-2.txt"), "").unwrap();
    let kept = root.join("a/report.txt");
    let moved = root.join("b/moved/report-2.txt");
    let ask = |hits: Option<Vec<PathBuf>>, query: &'static str| {
        let root = root.clone();
        let socket = temp.path().join("index.sock");
        async move {
            let _ = fs::remove_file(&socket);
            let server = hits.map(|hits| {
                let listener = tokio::net::UnixListener::bind(&socket).unwrap();
                tokio::spawn(async move {
                    let (stream, _) = listener.accept().await.unwrap();
                    let mut stream = BufReader::new(stream);
                    let mut line = String::new();
                    stream.read_line(&mut line).await.unwrap();
                    let hits: Vec<_> = hits
                        .iter()
                        .map(|path| serde_json::json!({ "path": path }))
                        .collect();
                    let reply = serde_json::json!({"rep": "Hits", "data": {"hits": hits, "scanning": null}});
                    stream
                        .write_all(format!("{reply}\n").as_bytes())
                        .await
                        .unwrap();
                })
            });
            let request = crate::finder::Request {
                place: Place::Search {
                    root,
                    query: query.into(),
                    backend: crate::plugins::SearchBackend::Indexed,
                },
                hidden: false,
                sort: Sort::Name,
                descending: false,
                cancel: Cancel::default(),
                tags: None,
                index: true,
                socket: Some(socket),
            };
            let pool = std::sync::Arc::new(tokio::sync::Semaphore::new(1));
            let answers: Vec<_> = crate::finder::load(pool, request)
                .map(Result::unwrap)
                .collect()
                .await;
            if let Some(server) = server {
                server.await.unwrap();
            }
            answers
        }
    };
    // Index à jour : une réponse, sans toucher au disque.
    let answers = ask(Some(vec![kept.clone()]), "report").await;
    assert_eq!(answers.len(), 1);
    assert!(!answers[0].live && !answers[0].more);
    assert_eq!(answers[0].entries.len(), 1);
    // Un chemin disparu : l'index aussitôt, puis l'élément déplacé.
    let stale = root.join("b/report-2.txt");
    let answers = ask(Some(vec![kept.clone(), stale]), "report").await;
    assert_eq!(answers.len(), 2);
    assert!(answers[0].more && answers[0].entries.len() == 1);
    assert!(answers[1].live && !answers[1].more);
    assert_eq!(
        found_names(&answers[1]),
        [kept.to_str().unwrap(), moved.to_str().unwrap()]
    );
    // Rien dans l'index, pas d'index, ou une recherche qu'il ne sait pas
    // faire : le disque.
    for (hits, query) in [
        (Some(Vec::new()), "report"),
        (None, "report"),
        (None, "ext:txt"),
    ] {
        let answers = ask(hits, query).await;
        assert_eq!(answers.len(), 1, "{query}");
        assert!(answers[0].live);
        assert_eq!(answers[0].entries.len(), 2, "{query}");
    }
}

/// Mesure locale : `SCOUT_FIND=<nom> cargo test -- --ignored live_search_bench --nocapture`.
#[test]
#[ignore]
fn live_search_bench() {
    let (Some(name), Some(home)) = (std::env::var_os("SCOUT_FIND"), std::env::var_os("HOME"))
    else {
        return;
    };
    let start = std::time::Instant::now();
    let listing = scout_fs::search_from(
        Path::new(&home),
        name.to_str().unwrap(),
        &[],
        Vec::new(),
        false,
        &Cancel::default(),
    )
    .unwrap();
    eprintln!(
        "{:?}, {} found, partial {}",
        start.elapsed(),
        listing.entries.len(),
        listing.partial
    );
}

/// Les réglages d'avant le nom KFiles le portent écrit : repris ; un nom
/// choisi reste (MLG-830).
#[test]
fn saved_former_name_becomes_kfiles() {
    let dir = tempfile::tempdir().unwrap();
    let roots = crate::config::Roots {
        home: dir.path().into(),
        config: dir.path().join("config"),
        data: dir.path().join("data"),
        state: dir.path().join("state"),
    };
    for (saved, shown) in [("HyprFiles", "KFiles"), ("Mes fichiers", "Mes fichiers")] {
        let settings = crate::config::Settings {
            name: saved.into(),
            ..Default::default()
        };
        config::save(&roots.settings(), &settings).unwrap();
        assert_eq!(crate::config::Settings::load(&roots).unwrap().name, shown);
    }
}
