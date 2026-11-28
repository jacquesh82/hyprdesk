use crate::{
    browser::{Slot, visible},
    cli,
    config::{self, SavedTab},
    fs::{self as scout_fs, Cancel},
    model::{Kind, Mode, Place, Sort, encode_path},
    operations::{self, Collision, Operation},
    preview,
};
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
    assert_eq!(
        operations::execute(Operation::Undo(result.undo), &cancel, |_| {}).completed,
        1
    );
    assert!(!kept.exists());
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
