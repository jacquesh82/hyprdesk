//! Essais d'interaction : un `App` sans fenêtre, piloté par `update` comme
//! le fait iced (MLG-567). Les tâches rendues ne sont pas exécutées : seul
//! l'état après chaque message est observé.

use crate::{
    app::{App, Message},
    browser::{
        Action, Browser, Dialog, Drag, Menu, NavAction, Pane, PanelAction, PeekAction, PickAction,
        PrefAction, Tab, TabAction, TextCommand,
    },
    cli::Request,
    config::Roots,
    fs::{self as scout_fs, Cancel},
    model::{Mode, Place, Sort},
    pointer::PointerEvent,
};
use iced::{Point, Size, keyboard::Modifiers, window};
use std::{
    collections::HashSet,
    path::{Path, PathBuf},
};

const FILES: [&str; 5] = ["a.txt", "b.txt", "c.txt", "d.txt", "e.txt"];
const TAB: u64 = 9000;

/// Un `App` aux racines jetables, avec une fenêtre (sans surface) dont
/// l'onglet liste un dossier de cinq fichiers et d'un sous-dossier.
struct Bench {
    app: App,
    id: window::Id,
    folder: PathBuf,
    _root: tempfile::TempDir,
}

impl Bench {
    fn new() -> Self {
        let root = tempfile::tempdir().unwrap();
        let home = root.path().join("home");
        let folder = home.join("work");
        std::fs::create_dir_all(folder.join("sub")).unwrap();
        for name in FILES {
            std::fs::write(folder.join(name), name).unwrap();
        }
        let roots = Roots {
            config: root.path().join("config"),
            data: root.path().join("data"),
            state: root.path().join("state"),
            home,
        };
        let (mut app, _) = App::boot(
            roots,
            Request::Open {
                paths: vec![],
                windows: false,
            },
            None,
        );
        let id = window::Id::unique();
        let mut tab = Tab::new(TAB, Place::Local(folder.clone()), Mode::List);
        fill(&mut tab, &folder);
        let mut browser = Browser::new(Pane::new(vec![tab], 0), Size::new(1000., 700.));
        browser.dialog = None;
        app.browsers.insert(id, browser);
        Self {
            app,
            id,
            folder,
            _root: root,
        }
    }

    fn act(&mut self, action: Action) {
        let _ = self.app.update(Message::Act(self.id, action));
    }

    fn pointer(&mut self, event: PointerEvent) {
        let _ = self.app.update(Message::Pointer(self.id, event));
    }

    fn modifiers(&mut self, modifiers: Modifiers) {
        let _ = self.app.update(Message::Modifiers(self.id, modifiers));
    }

    /// Touche qu'aucun champ n'a prise.
    fn key(&mut self, key: &str, modifiers: Modifiers) {
        let _ = self.app.update(Message::Key {
            window: self.id,
            key: iced::keyboard::Key::Character(key.into()),
            modifiers,
            captured: false,
        });
    }

    fn browser(&self) -> &Browser {
        &self.app.browsers[&self.id]
    }

    fn index(&self, name: &str) -> usize {
        let path = self.folder.join(name);
        self.browser()
            .tab()
            .slot()
            .entries
            .iter()
            .position(|entry| entry.path == path)
            .unwrap()
    }

    /// Appui sur un élément, comme la vue l'émet : le pointeur, puis l'élément.
    fn press(&mut self, name: &str) {
        let index = self.index(name);
        self.pointer(PointerEvent::LeftPress(Point::new(100., 100.)));
        self.act(Action::Pick(PickAction::Entry {
            tab: self.browser().tab().id,
            slot: self.browser().tab().active,
            index,
            path: self.folder.join(name),
            open: false,
            menu: false,
        }));
    }

    fn click(&mut self, name: &str) {
        self.press(name);
        self.pointer(PointerEvent::LeftRelease);
    }

    fn right_click(&mut self, name: &str) {
        let index = self.index(name);
        self.pointer(PointerEvent::RightPress(Point::new(100., 100.)));
        self.act(Action::Pick(PickAction::Entry {
            tab: self.browser().tab().id,
            slot: self.browser().tab().active,
            index,
            path: self.folder.join(name),
            open: false,
            menu: true,
        }));
    }

    fn selected(&self) -> HashSet<PathBuf> {
        self.browser().tab().slot().selected.clone()
    }

    fn names(&self, names: &[&str]) -> HashSet<PathBuf> {
        names.iter().map(|name| self.folder.join(name)).collect()
    }
}

fn fill(tab: &mut Tab, folder: &Path) {
    let listing = scout_fs::list(
        &Place::Local(folder.to_owned()),
        false,
        Sort::Name,
        false,
        &Cancel::default(),
        None,
    )
    .unwrap();
    let slot = tab.slot_mut();
    slot.entries = listing.entries;
    slot.generation = 1;
}

// ── Sélection ────────────────────────────────────────────────────────────

#[test]
fn selection_told_to_the_desktop_once_per_change() {
    let mut bench = Bench::new();
    assert_eq!(
        bench.app.selection_to_publish(false),
        None,
        "rien de choisi"
    );
    bench.click(FILES[0]);
    let first = bench.folder.join(FILES[0]);
    assert_eq!(
        bench.app.selection_to_publish(false),
        Some(vec![first.clone()])
    );
    assert_eq!(bench.app.selection_to_publish(false), None, "déjà dite");
    assert_eq!(
        bench.app.selection_to_publish(true),
        Some(vec![first]),
        "redite quand la fenêtre reprend le clavier"
    );
    bench.act(Action::Pick(PickAction::SelectAll));
    let all = bench.app.selection_to_publish(false).unwrap();
    assert_eq!(all.len(), bench.browser().tab().slot().entries.len());
}

#[test]
fn a_click_selects_one_entry_and_replaces_the_selection() {
    let mut bench = Bench::new();
    bench.click("a.txt");
    assert_eq!(bench.selected(), bench.names(&["a.txt"]));
    bench.click("c.txt");
    assert_eq!(bench.selected(), bench.names(&["c.txt"]));
    assert_eq!(
        bench.browser().tab().slot().cursor,
        Some(bench.index("c.txt"))
    );
}

#[test]
fn shift_click_extends_from_the_anchor_and_control_click_toggles() {
    let mut bench = Bench::new();
    bench.click("a.txt");
    bench.modifiers(Modifiers::SHIFT);
    bench.click("c.txt");
    assert_eq!(bench.selected(), bench.names(&["a.txt", "b.txt", "c.txt"]));
    bench.modifiers(Modifiers::CTRL);
    bench.click("b.txt");
    assert_eq!(bench.selected(), bench.names(&["a.txt", "c.txt"]));
    bench.click("e.txt");
    assert_eq!(bench.selected(), bench.names(&["a.txt", "c.txt", "e.txt"]));
}

#[test]
fn select_all_then_clear_selection() {
    let mut bench = Bench::new();
    bench.act(Action::Pick(PickAction::SelectAll));
    assert_eq!(bench.selected().len(), FILES.len() + 1);
    bench.act(Action::Pick(PickAction::ClearSelection));
    assert!(bench.selected().is_empty());
    assert_eq!(bench.browser().tab().slot().cursor, None);
}

#[test]
fn a_stale_entry_message_is_ignored() {
    let mut bench = Bench::new();
    bench.click("a.txt");
    // La liste a changé entre le rendu et le clic : l'index ne désigne plus
    // ce chemin.
    bench.act(Action::Pick(PickAction::Entry {
        tab: TAB,
        slot: 0,
        index: bench.index("b.txt"),
        path: bench.folder.join("gone.txt"),
        open: false,
        menu: false,
    }));
    assert_eq!(bench.selected(), bench.names(&["a.txt"]));
    bench.act(Action::Pick(PickAction::Entry {
        tab: TAB + 1,
        slot: 0,
        index: 0,
        path: bench.folder.join("a.txt"),
        open: false,
        menu: false,
    }));
    assert_eq!(bench.selected(), bench.names(&["a.txt"]));
}

#[test]
fn arrows_move_the_cursor_and_shift_extends() {
    let mut bench = Bench::new();
    bench.click("b.txt");
    bench.act(Action::Pick(PickAction::MoveCursor(1, false)));
    assert_eq!(bench.selected(), bench.names(&["c.txt"]));
    bench.act(Action::Pick(PickAction::MoveCursor(2, true)));
    assert_eq!(bench.selected(), bench.names(&["c.txt", "d.txt", "e.txt"]));
    // Au-delà de la fin : le curseur reste sur le dernier élément.
    bench.act(Action::Pick(PickAction::MoveCursor(100, false)));
    let last = bench.browser().tab().slot().entries.len() - 1;
    assert_eq!(bench.browser().tab().slot().cursor, Some(last));
    assert_eq!(bench.selected().len(), 1);
}

#[test]
fn right_click_keeps_a_multiple_selection_and_opens_the_menu() {
    let mut bench = Bench::new();
    bench.click("a.txt");
    bench.modifiers(Modifiers::SHIFT);
    bench.click("c.txt");
    bench.modifiers(Modifiers::empty());
    bench.right_click("b.txt");
    assert_eq!(bench.selected(), bench.names(&["a.txt", "b.txt", "c.txt"]));
    assert!(matches!(
        bench.browser().dialog,
        Some(Dialog::Context {
            menu: Menu::Items,
            ..
        })
    ));
    assert!(bench.browser().drag.is_none());
    // Hors de la sélection : le clic droit choisit l'élément visé.
    bench.act(Action::Panel(PanelAction::Dismiss));
    bench.right_click("e.txt");
    assert_eq!(bench.selected(), bench.names(&["e.txt"]));
}

// ── Glisser ──────────────────────────────────────────────────────────────

#[test]
fn a_press_becomes_a_drag_only_past_the_threshold() {
    let mut bench = Bench::new();
    bench.press("a.txt");
    let drag = bench.browser().drag.as_ref().unwrap();
    assert!(!drag.active);
    assert_eq!(drag.paths, vec![bench.folder.join("a.txt")]);
    bench.pointer(PointerEvent::Move(Point::new(
        100. + Drag::THRESHOLD - 1.,
        100.,
    )));
    assert!(!bench.browser().drag.as_ref().unwrap().active);
    bench.pointer(PointerEvent::Move(Point::new(
        100. + Drag::THRESHOLD + 1.,
        100.,
    )));
    assert!(bench.browser().drag.as_ref().unwrap().active);
    // Revenu près du départ : c'est toujours un glissé.
    bench.pointer(PointerEvent::Move(Point::new(101., 100.)));
    assert!(bench.browser().drag.as_ref().unwrap().active);
}

#[test]
fn pressing_inside_a_multiple_selection_keeps_it_for_the_drag() {
    let mut bench = Bench::new();
    bench.click("a.txt");
    bench.modifiers(Modifiers::SHIFT);
    bench.click("c.txt");
    bench.modifiers(Modifiers::empty());

    // Glissée : la sélection part entière et le reste.
    bench.press("b.txt");
    assert_eq!(bench.selected().len(), 3);
    assert_eq!(bench.browser().drag.as_ref().unwrap().paths.len(), 3);
    bench.pointer(PointerEvent::Move(Point::new(200., 200.)));
    bench.pointer(PointerEvent::LeftRelease);
    assert_eq!(bench.selected().len(), 3);
    assert!(bench.browser().drag.is_none());

    // Relâchée sans glisser : elle se réduit à l'élément appuyé.
    bench.press("b.txt");
    assert_eq!(bench.selected().len(), 3);
    bench.pointer(PointerEvent::LeftRelease);
    assert_eq!(bench.selected(), bench.names(&["b.txt"]));
}

#[test]
fn a_new_press_forgets_the_previous_drag() {
    let mut bench = Bench::new();
    bench.press("a.txt");
    bench.pointer(PointerEvent::Move(Point::new(300., 300.)));
    bench.pointer(PointerEvent::LeftPress(Point::new(10., 10.)));
    assert!(bench.browser().drag.is_none());
}

// ── Onglets ──────────────────────────────────────────────────────────────

#[test]
fn tabs_open_switch_close_and_reopen() {
    let mut bench = Bench::new();
    let home = bench.app.roots.home.clone();
    bench.act(Action::Tab(TabAction::NewTab));
    {
        let pane = bench.browser().pane();
        assert_eq!((pane.tabs.len(), pane.active), (2, 1));
        assert_eq!(pane.tab().place(), &Place::Local(home.clone()));
    }
    bench.act(Action::Tab(TabAction::Tab(0)));
    assert_eq!(bench.browser().pane().active, 0);
    assert_eq!(bench.browser().tab().id, TAB);
    // Un index hors des onglets ne change rien.
    bench.act(Action::Tab(TabAction::Tab(7)));
    assert_eq!(bench.browser().pane().active, 0);

    bench.act(Action::Tab(TabAction::CloseTab(1)));
    assert_eq!(bench.browser().pane().tabs.len(), 1);
    assert_eq!(bench.browser().tab().id, TAB);

    bench.act(Action::Tab(TabAction::ReopenTab));
    let pane = bench.browser().pane();
    assert_eq!((pane.tabs.len(), pane.active), (2, 1));
    assert_eq!(pane.tab().place(), &Place::Local(home));
    // Plus rien à rouvrir.
    bench.act(Action::Tab(TabAction::ReopenTab));
    assert_eq!(bench.browser().pane().tabs.len(), 2);
}

#[test]
fn closing_a_tab_before_the_active_one_keeps_the_same_tab_active() {
    let mut bench = Bench::new();
    bench.act(Action::Tab(TabAction::NewTab));
    bench.act(Action::Tab(TabAction::NewTab));
    let active = bench.browser().tab().id;
    bench.act(Action::Tab(TabAction::CloseTab(0)));
    let pane = bench.browser().pane();
    assert_eq!((pane.tabs.len(), pane.active), (2, 1));
    assert_eq!(pane.tab().id, active);
}

#[test]
fn closing_the_last_tab_leaves_the_window_to_close() {
    let mut bench = Bench::new();
    bench.act(Action::Tab(TabAction::CloseTab(0)));
    // L'onglet reste : c'est la fenêtre qui se ferme (Message::Close).
    assert_eq!(bench.browser().pane().tabs.len(), 1);
}

#[test]
fn the_selection_belongs_to_its_tab() {
    let mut bench = Bench::new();
    bench.click("a.txt");
    bench.act(Action::Tab(TabAction::NewTab));
    assert!(bench.selected().is_empty());
    bench.act(Action::Tab(TabAction::Tab(0)));
    assert_eq!(bench.selected(), bench.names(&["a.txt"]));
}

// ── Dialogues ────────────────────────────────────────────────────────────

#[test]
fn escape_closes_the_dialog_first_then_clears_the_selection() {
    let mut bench = Bench::new();
    bench.click("a.txt");
    bench.act(Action::Panel(PanelAction::Settings));
    assert!(matches!(bench.browser().dialog, Some(Dialog::Settings)));
    bench.act(Action::Panel(PanelAction::Dismiss));
    assert!(bench.browser().dialog.is_none());
    assert_eq!(bench.selected(), bench.names(&["a.txt"]));
    bench.act(Action::Panel(PanelAction::Dismiss));
    assert!(bench.selected().is_empty());
}

/// Ctrl tenu depuis Ctrl+L ou Ctrl+F : le champ, né après l'appui, laisse
/// passer Ctrl+A et Ctrl+V. Elles ne doivent pas viser les fichiers (MLG-621).
#[test]
fn held_control_keeps_editing_keys_in_the_field_it_opened() {
    for opener in ["l", "f"] {
        let mut bench = Bench::new();
        bench.modifiers(Modifiers::CTRL);
        bench.key(opener, Modifiers::CTRL);
        bench.key("a", Modifiers::CTRL);
        assert!(bench.selected().is_empty(), "Ctrl+{opener}");
        // Relâché puis repris hors du champ : Ctrl+A vise les fichiers.
        bench.modifiers(Modifiers::empty());
        bench.modifiers(Modifiers::CTRL);
        bench.key("a", Modifiers::CTRL);
        assert_eq!(bench.selected().len(), FILES.len() + 1, "Ctrl+{opener}");
    }
}

#[test]
fn escape_leaves_the_address_bar_before_touching_the_selection() {
    let mut bench = Bench::new();
    bench.click("a.txt");
    bench.act(Action::Nav(NavAction::EditPath));
    assert_eq!(
        bench.browser().path_input.as_deref(),
        Some(bench.folder.to_str().unwrap())
    );
    bench.act(Action::Panel(PanelAction::Dismiss));
    assert!(bench.browser().path_input.is_none());
    assert_eq!(bench.selected(), bench.names(&["a.txt"]));
}

#[test]
fn rename_needs_a_current_entry_and_starts_from_its_name() {
    let mut bench = Bench::new();
    bench.act(Action::Panel(PanelAction::Form(TextCommand::Rename)));
    assert!(bench.browser().dialog.is_none());
    bench.click("b.txt");
    bench.act(Action::Panel(PanelAction::Form(TextCommand::Rename)));
    assert!(matches!(
        &bench.browser().dialog,
        Some(Dialog::Text {
            command: TextCommand::Rename,
            value,
        }) if value == "b.txt"
    ));
}

#[test]
fn an_invalid_name_keeps_the_form_open_with_a_message() {
    let mut bench = Bench::new();
    bench.act(Action::Panel(PanelAction::Form(TextCommand::Folder)));
    bench.act(Action::Panel(PanelAction::FormInput("a/b".into())));
    bench.act(Action::Panel(PanelAction::SubmitForm));
    assert!(matches!(
        &bench.browser().dialog,
        Some(Dialog::Text { value, .. }) if value == "a/b"
    ));
    assert!(bench.browser().status.is_some());
    assert!(bench.app.jobs.is_empty());
    assert!(!bench.folder.join("a").exists());
}

#[test]
fn a_cancelled_form_creates_nothing() {
    let mut bench = Bench::new();
    bench.act(Action::Panel(PanelAction::Form(TextCommand::Folder)));
    bench.act(Action::Panel(PanelAction::FormInput("new".into())));
    bench.act(Action::Panel(PanelAction::Dismiss));
    assert!(bench.browser().dialog.is_none());
    assert!(bench.app.jobs.is_empty());
    assert!(!bench.folder.join("new").exists());
}

#[test]
fn a_valid_form_closes_and_queues_the_operation() {
    let mut bench = Bench::new();
    bench.act(Action::Panel(PanelAction::Form(TextCommand::Folder)));
    bench.act(Action::Panel(PanelAction::FormInput("new".into())));
    bench.act(Action::Panel(PanelAction::SubmitForm));
    assert!(bench.browser().dialog.is_none());
    assert_eq!(bench.app.jobs.len(), 1);
}

#[test]
fn messages_for_an_unknown_window_change_nothing() {
    let mut bench = Bench::new();
    bench.click("a.txt");
    let other = window::Id::unique();
    let _ = bench
        .app
        .update(Message::Act(other, Action::Pick(PickAction::SelectAll)));
    let _ = bench.app.update(Message::Pointer(
        other,
        PointerEvent::LeftPress(Point::ORIGIN),
    ));
    assert_eq!(bench.selected(), bench.names(&["a.txt"]));
    assert_eq!(bench.app.browsers.len(), 1);
}

#[test]
fn dragging_a_column_handle_resizes_it_and_follows_the_pointer() {
    use crate::columns::Column;
    let mut bench = Bench::new();
    let start = bench.app.settings.list_columns.width(Column::Size);
    // L'appui est relevé avant le message de la poignée, comme en vrai.
    bench.pointer(PointerEvent::LeftPress(Point::new(600., 20.)));
    bench.act(Action::Tab(TabAction::ColumnGrab(Column::Size)));
    // Sans suivi, les mouvements n'arriveraient jamais en session.
    assert!(bench.browser().tracks_pointer());
    bench.pointer(PointerEvent::Move(Point::new(560., 25.)));
    assert_eq!(
        bench.app.settings.list_columns.width(Column::Size),
        start + 40.
    );
    bench.pointer(PointerEvent::LeftRelease);
    assert!(!bench.browser().tracks_pointer());
    // Le relâchement fini, le pointeur ne la change plus.
    bench.pointer(PointerEvent::Move(Point::new(100., 25.)));
    assert_eq!(
        bench.app.settings.list_columns.width(Column::Size),
        start + 40.
    );
    // Double-clic sur la poignée : largeur d'origine.
    bench.act(Action::Tab(TabAction::ColumnWidthReset(Column::Size)));
    assert_eq!(
        bench.app.settings.list_columns.width(Column::Size),
        Column::Size.default_width()
    );
}

#[test]
fn the_header_menu_shows_and_hides_columns() {
    use crate::columns::{Column, ListColumns};
    let mut bench = Bench::new();
    bench.pointer(PointerEvent::RightPress(Point::new(400., 20.)));
    bench.act(Action::Tab(TabAction::ColumnsMenu));
    assert!(matches!(
        bench.browser().dialog,
        Some(Dialog::Context {
            menu: Menu::Columns,
            at
        }) if at == Point::new(400., 20.)
    ));
    bench.act(Action::Tab(TabAction::ToggleColumn(Column::Owner)));
    assert!(bench.app.settings.list_columns.visible(Column::Owner));
    bench.act(Action::Tab(TabAction::ToggleColumn(Column::Type)));
    assert!(!bench.app.settings.list_columns.visible(Column::Type));
    bench.act(Action::Tab(TabAction::ResetColumns));
    assert_eq!(bench.app.settings.list_columns, ListColumns::default());
}

// MLG-579 : le chemin des Informations, cliquable.

#[test]
fn the_info_path_splits_into_folders_that_reveal_the_next_step() {
    let segments = crate::ui::path_segments(Path::new("/home/me/video/clip.mp4"));
    let labels: Vec<_> = segments.iter().map(|(label, _)| label.as_str()).collect();
    assert_eq!(labels, ["/", "home/", "me/", "video/", "clip.mp4"]);
    let targets: Vec<_> = segments.iter().map(|(_, target)| target.clone()).collect();
    assert_eq!(
        targets,
        [
            PathBuf::from("/home"),
            PathBuf::from("/home/me"),
            PathBuf::from("/home/me/video"),
            PathBuf::from("/home/me/video/clip.mp4"),
            PathBuf::from("/home/me/video/clip.mp4"),
        ]
    );
    assert_eq!(
        crate::ui::path_segments(Path::new("/")),
        [("/".to_owned(), PathBuf::from("/"))]
    );
}

#[test]
fn a_path_segment_opens_its_folder_with_the_item_selected() {
    let mut bench = Bench::new();
    let sub = bench.folder.join("sub");
    bench.act(Action::Nav(NavAction::Navigate(
        crate::browser::Route::Local(sub.clone()),
    )));
    assert_eq!(bench.browser().tab().place(), &Place::Local(sub.clone()));
    bench.act(Action::Panel(PanelAction::Properties));
    assert!(matches!(bench.browser().dialog, Some(Dialog::Properties)));
    let target = bench.folder.join("b.txt");
    bench.act(Action::Nav(NavAction::Reveal(target.clone())));
    let browser = bench.browser();
    assert!(browser.dialog.is_none(), "Informations refermées");
    assert_eq!(browser.tab().place(), &Place::Local(bench.folder.clone()));
    assert_eq!(browser.tab().reveal.as_ref(), Some(&target));
    assert_eq!(browser.tab().back.last(), Some(&Place::Local(sub)));
}

// MLG-582 : sommes de contrôle des Informations.

#[test]
fn checksums_start_on_demand_or_on_a_pasted_sum_and_land_in_the_tab() {
    use crate::browser::PeekAction;
    let mut bench = Bench::new();
    bench.click("a.txt");
    let path = bench.folder.join("a.txt");
    // Une saisie qui n'est pas une somme ne lance rien.
    bench.act(Action::Peek(PeekAction::ChecksumExpected("abc".into())));
    let state = bench.browser().tab().checksums.clone().unwrap();
    assert_eq!((state.path.as_path(), state.busy), (path.as_path(), false));
    assert_eq!(state.expected, "abc");
    // Une somme collée lance le calcul, la saisie gardée.
    let sum = "0".repeat(64);
    bench.act(Action::Peek(PeekAction::ChecksumExpected(sum.clone())));
    let tab = bench.browser().tab();
    let state = tab.checksums.clone().unwrap();
    assert!(state.busy && state.expected == sum);
    let generation = tab.checksum_generation;
    let tab_id = tab.id;
    // Un résultat d'un calcul périmé est écarté.
    let _ = bench.app.update(Message::Checksummed {
        window: bench.id,
        tab: tab_id,
        generation: generation + 1,
        path: path.clone(),
        result: Ok(vec![]),
    });
    assert!(bench.browser().tab().checksums.as_ref().unwrap().busy);
    let sums = vec![(crate::checksum::Algo::Sha256, "1".repeat(64))];
    let _ = bench.app.update(Message::Checksummed {
        window: bench.id,
        tab: tab_id,
        generation,
        path,
        result: Ok(sums.clone()),
    });
    let state = bench.browser().tab().checksums.clone().unwrap();
    assert!(!state.busy);
    assert_eq!(state.result, Some(Ok(sums)));
    // Plugin coupé : les sommes s'effacent et « Calculer » ne fait rien.
    bench.act(Action::Service(
        crate::browser::ServiceAction::ChecksumEnabled(false),
    ));
    assert!(bench.browser().tab().checksums.is_none());
    bench.act(Action::Peek(PeekAction::Checksum));
    assert!(bench.browser().tab().checksums.is_none());
}

// MLG-583 : le bouton ⋯ ouvre un menu, plus une fenêtre.

#[test]
fn the_actions_button_opens_a_menu_that_escape_closes() {
    let mut bench = Bench::new();
    bench.act(Action::Shell(crate::browser::ShellAction::Actions));
    assert!(matches!(
        bench.browser().dialog,
        Some(Dialog::Context {
            menu: Menu::Actions,
            ..
        })
    ));
    bench.act(Action::Panel(PanelAction::Dismiss));
    assert!(bench.browser().dialog.is_none());
}

// MLG-585 : barre d'état.

#[test]
fn the_status_summary_counts_folders_files_and_the_selected_size() {
    let mut bench = Bench::new();
    bench.click("a.txt");
    bench.modifiers(Modifiers::CTRL);
    bench.click("b.txt");
    bench.modifiers(Modifiers::empty());
    let slot = bench.browser().tab().slot();
    let summary = crate::status::summary(&slot.entries, &slot.selected);
    assert_eq!((summary.folders, summary.files), (1, 5));
    assert_eq!((summary.selected, summary.selected_folders), (2, 0));
    assert_eq!(
        summary.selected_size,
        ("a.txt".len() + "b.txt".len()) as u64
    );
    let (free, total) = crate::status::free_space(&bench.folder).unwrap();
    assert!(total > 0 && free <= total);
    assert!(crate::status::free_space(Path::new("/nonexistent/hyprfiles")).is_none());
}

#[test]
fn free_space_lands_only_on_the_place_still_shown() {
    let mut bench = Bench::new();
    let tab = bench.browser().tab().id;
    let other = bench.folder.join("sub");
    for (path, kept) in [(other, false), (bench.folder.clone(), true)] {
        let _ = bench.app.update(Message::FreeSpace {
            window: bench.id,
            tab,
            path,
            space: Some((1, 2)),
        });
        assert_eq!(bench.browser().tab().free_space.is_some(), kept);
    }
}

// MLG-586 : archive chiffrée, mot de passe demandé puis extraction reprise.

#[test]
fn a_locked_archive_opens_the_password_window_and_retries_with_it() {
    use crate::{backend::Password, browser::FileAction, operations::Operation};
    let mut bench = Bench::new();
    let archive = bench.folder.join("locked.7z");
    let outcome = crate::operations::Outcome {
        locked: vec![archive.clone()],
        wrong_password: true,
        ..Default::default()
    };
    let _ = bench.app.update(Message::JobDone(0, outcome));
    assert!(matches!(
        &bench.browser().dialog,
        Some(Dialog::Unlock { archives, wrong: true, .. }) if *archives == vec![archive.clone()]
    ));
    // Vide : rien ne part, la fenêtre reste.
    bench.act(Action::File(FileAction::SubmitUnlock));
    assert!(matches!(
        bench.browser().dialog,
        Some(Dialog::Unlock { .. })
    ));
    bench.act(Action::File(FileAction::UnlockPassword(Password::new(
        "pw".into(),
    ))));
    let jobs = bench.app.jobs.len();
    bench.act(Action::File(FileAction::SubmitUnlock));
    assert!(bench.browser().dialog.is_none());
    assert_eq!(bench.app.jobs.len(), jobs + 1);
    assert!(matches!(
        &bench.app.jobs.back().unwrap().operation,
        Operation::Extract { archives, password: Some(p) } if *archives == vec![archive] && p.get() == "pw"
    ));
}

// MLG-590 puis MLG-592 : plugin Compression, une archive ouverte (double
// clic, Entrée) montre son contenu ; plugin coupé, l'application par défaut.

#[test]
fn opening_an_archive_shows_its_content_when_the_compression_plugin_is_on() {
    use crate::archive_content::{Listing, Member};
    use crate::browser::{Action, ArchiveAction, ArchiveState};
    use crate::operations::Operation;
    let mut bench = Bench::new();
    let archive = bench.folder.join("photos.tar.gz");
    std::fs::write(&archive, b"x").unwrap();
    let open = |bench: &mut Bench| {
        let entry = crate::fs::entry(archive.clone()).unwrap();
        let _ = bench.app.update(Message::Opened(
            bench.id,
            Ok(entry),
            crate::app::OpenTarget::Current,
        ));
    };
    assert!(bench.app.settings.plugins.archive);
    let jobs = bench.app.jobs.len();
    open(&mut bench);
    // Une fenêtre d'archive, rien d'extrait d'office ; rouverte : la même.
    assert_eq!(bench.app.jobs.len(), jobs);
    assert_eq!(bench.app.archives.len(), 1);
    open(&mut bench);
    assert_eq!(bench.app.archives.len(), 1);
    let (&window, view) = bench.app.archives.iter().next().unwrap();
    assert_eq!(view.path, archive);
    assert_eq!(view.destination, bench.folder.display().to_string());
    assert!(matches!(view.state, ArchiveState::Loading));
    // Liste lue : un dossier seul à la racine se déplie.
    let member = |path: &str, folder: bool| Member {
        raw: path.into(),
        path: path.into(),
        folder,
        size: 3,
        ..Default::default()
    };
    let generation = view.generation;
    let _ = bench.app.update(Message::ArchiveListed(
        window,
        generation,
        Ok(Listing {
            members: vec![
                member("photos", true),
                member("photos/a.jpg", false),
                member("photos/b.jpg", false),
            ],
            truncated: false,
        }),
    ));
    assert!(bench.app.archives[&window].expanded.contains("photos"));
    let act = |bench: &mut Bench, action: ArchiveAction| {
        let _ = bench
            .app
            .update(Message::Act(window, Action::Archive(action)));
    };
    // Tout coché, puis un fichier retiré : l'autre seul s'extrait.
    act(&mut bench, ArchiveAction::All(true));
    act(
        &mut bench,
        ArchiveAction::Check("photos/a.jpg".into(), false),
    );
    let target = bench.folder.join("out");
    act(
        &mut bench,
        ArchiveAction::Destination(target.display().to_string()),
    );
    act(&mut bench, ArchiveAction::Extract(true));
    assert_eq!(bench.app.jobs.len(), jobs + 1);
    assert!(matches!(
        &bench.app.jobs.back().unwrap().operation,
        Operation::ExtractPart { archive: a, members, destination, password: None }
            if *a == archive
                && *members == vec![("photos/b.jpg".to_string(), "photos/b.jpg".to_string())]
                && *destination == target
    ));
    // Plugin coupé : l'application par défaut s'en charge.
    bench.app.settings.plugins.archive = false;
    let _ = bench.app.update(Message::Closed(window));
    open(&mut bench);
    assert!(bench.app.archives.is_empty());
}

#[test]
fn extraction_destination_expands_home_and_refuses_a_relative_path() {
    use crate::app::archive::destination_path;
    let home = std::path::Path::new("/home/u");
    assert_eq!(
        destination_path(" ~/Téléchargements ", home),
        Some("/home/u/Téléchargements".into())
    );
    assert_eq!(destination_path("~", home), Some("/home/u".into()));
    assert_eq!(destination_path("/srv/x", home), Some("/srv/x".into()));
    assert_eq!(destination_path("relatif", home), None);
    assert_eq!(destination_path("", home), None);
}

// Le double clic lance l'application par défaut, image et vidéo comprises :
// le Coup d'œil à sa place (MLG-595) rendait « Toujours utiliser » sans effet.
#[test]
fn double_clicking_a_video_does_not_open_the_quick_look() {
    let mut bench = Bench::new();
    let film = bench.folder.join("film.mkv");
    std::fs::write(&film, b"x").unwrap();
    let entry = scout_fs::entry(film.clone()).unwrap();
    let id = bench.id;
    let browser = bench.app.browsers.get_mut(&id).unwrap();
    browser.tab_mut().slot_mut().entries.push(entry);
    let index = bench.index("film.mkv");
    let (tab, slot) = (bench.browser().tab().id, bench.browser().tab().active);
    bench.act(Action::Pick(PickAction::Entry {
        tab,
        slot,
        index,
        path: film,
        open: true,
        menu: false,
    }));
    assert!(bench.browser().quicklook.is_none());
    // Espace l'ouvre toujours.
    bench.act(Action::Peek(PeekAction::QuickLook));
    assert!(bench.browser().quicklook.is_some());
}

// MLG-636 : un aperçu que plus rien ne montre est rendu.

impl Bench {
    /// Un aperçu chargé dans l'onglet, comme à la réponse du décodage.
    fn previewed(&mut self) {
        let path = self.folder.join("a.txt");
        let browser = self.app.browsers.get_mut(&self.id).unwrap();
        browser.tab_mut().preview = Some((path, Ok(crate::preview::Preview::Details)));
    }

    fn has_preview(&self) -> bool {
        self.browser().tab().preview.is_some()
    }
}

/// La pause ne vise que l'opération en cours ; celle qui attend son tour se
/// retire de la file sans commencer.
#[test]
fn operations_pause_and_stop_one_by_one() {
    use crate::browser::FileAction;
    use std::sync::atomic::Ordering;
    let mut bench = Bench::new();
    let copy = |bench: &Bench| crate::operations::Operation::Transfer {
        sources: vec![bench.folder.join("a.txt")],
        destination: bench.folder.join("sub"),
        cut: false,
        collision: crate::operations::Collision::Stop,
    };
    for id in [901, 902] {
        let job = crate::browser::Job::new(id, copy(&bench), false);
        bench.app.jobs.push_back(job);
    }
    bench.app.active_job = Some(901);
    bench.act(Action::File(FileAction::PauseJob(902, true)));
    assert!(bench.app.jobs.iter().all(|job| !job.cancel.paused()));
    bench.act(Action::File(FileAction::PauseJob(901, true)));
    assert!(bench.app.jobs[0].cancel.paused());
    assert!(!bench.app.jobs[1].cancel.paused());

    bench.act(Action::File(FileAction::StopJob(902)));
    let waiting = &bench.app.jobs[1];
    assert!(waiting.outcome.as_ref().is_some_and(|out| out.cancelled));
    assert!(!bench.app.jobs[0].stopping());

    bench.act(Action::File(FileAction::PauseJob(901, false)));
    assert!(!bench.app.jobs[0].cancel.paused());
    // Écriture finale et suppression de la source : plus de pause.
    bench.app.jobs[0].progress.phase = crate::operations::Phase::Finish;
    bench.act(Action::File(FileAction::PauseJob(901, true)));
    assert!(!bench.app.jobs[0].cancel.paused());
    bench.act(Action::File(FileAction::StopJob(901)));
    assert!(bench.app.jobs[0].cancel.load(Ordering::Relaxed));
}

#[test]
fn closing_the_quick_look_releases_the_preview() {
    let mut bench = Bench::new();
    bench.app.settings.inspector = false;
    bench.click("a.txt");
    bench.act(Action::Peek(PeekAction::QuickLook));
    let look = bench.browser().quicklook.expect("Coup d'œil ouvert");
    bench.previewed();
    // Une action pendant qu'il est ouvert garde l'aperçu.
    bench.act(Action::Tab(TabAction::Mode(Mode::List)));
    assert!(
        bench.has_preview(),
        "gardé tant que le Coup d'œil est ouvert"
    );
    let _ = bench.app.update(Message::Closed(look));
    assert!(bench.browser().quicklook.is_none());
    assert!(!bench.has_preview(), "rendu à la fermeture");
}

#[test]
fn the_preview_stays_while_the_inspector_or_the_view_shows_it() {
    for (inspector, mode) in [
        (true, Mode::List),
        (false, Mode::Gallery),
        (false, Mode::Columns),
    ] {
        let mut bench = Bench::new();
        bench.app.settings.inspector = inspector;
        bench.click("a.txt");
        bench.act(Action::Peek(PeekAction::QuickLook));
        let look = bench.browser().quicklook.expect("Coup d'œil ouvert");
        let browser = bench.app.browsers.get_mut(&bench.id).unwrap();
        browser.tab_mut().mode = mode;
        bench.previewed();
        let _ = bench.app.update(Message::Closed(look));
        assert!(bench.has_preview(), "{inspector} {mode:?}");
    }
}

#[test]
fn closing_the_properties_releases_the_preview() {
    let mut bench = Bench::new();
    bench.app.settings.inspector = false;
    bench.click("a.txt");
    bench.act(Action::Panel(PanelAction::Properties));
    bench.previewed();
    bench.act(Action::Panel(PanelAction::Dismiss));
    assert!(bench.browser().dialog.is_none());
    assert!(!bench.has_preview());
}

/// MLG-647 : changer de profil change la vue sous les Réglages restés
/// ouverts, les raccourcis et la disposition ; revenir rend les retouches.
#[test]
fn a_behavior_profile_changes_view_shortcuts_and_layout_at_once() {
    use crate::{behavior::Profile, keymap::Keymap};
    let mut bench = Bench::new();
    bench.app.settings = crate::config::Settings::default();
    bench.act(Action::Pref(PrefAction::Keymap(Keymap::Nautilus)));
    bench.tab_mut().mode = Mode::Icons;
    bench.act(Action::Panel(PanelAction::Settings));

    bench.act(Action::Pref(PrefAction::Behavior(Profile::Windows)));
    assert!(matches!(bench.browser().dialog, Some(Dialog::Settings)));
    assert_eq!(bench.browser().tab().mode, Mode::List);
    assert_eq!(bench.app.settings.keymap, Keymap::Explorer);
    assert_eq!(bench.app.settings.layout, Profile::Windows.preset().layout);

    bench.act(Action::Pref(PrefAction::Behavior(Profile::Hyprdesk)));
    assert_eq!(bench.browser().tab().mode, Mode::Icons);
    assert_eq!(bench.app.settings.keymap, Keymap::Nautilus);
    bench.act(Action::Pref(PrefAction::BehaviorReset));
    assert_eq!(bench.app.settings.keymap, Keymap::Hyprfiles);
}

/// MLG-648 : « Comme le bureau » suit à chaud le profil de fenêtres publié ;
/// une vue choisie reste, et choisir un profil arrête le suivi.
#[test]
fn the_window_follows_the_profile_of_the_desktop() {
    use crate::{behavior::Profile, keymap::Keymap};
    fn publish(bench: &mut Bench, profile: &str) {
        let preferences = serde_json::from_value(serde_json::json!({
            "schema": 1, "smartui": false, "icon_theme": null, "font": null,
            "text_scale": 1.0, "language": "fr", "terminal": [],
            "window_profile": profile,
        }))
        .unwrap();
        let mut desktop = crate::desktop::Desktop::default();
        desktop.preferences = Some(preferences);
        let _ = bench.app.update(Message::Desktop(desktop));
    }
    let mut bench = Bench::new();
    bench.app.settings = crate::config::Settings::default();
    bench.tab_mut().mode = Mode::Icons;
    bench.act(Action::Panel(PanelAction::Settings));
    publish(&mut bench, "windows");
    assert_eq!(bench.app.settings.behavior, Profile::Windows);
    assert_eq!(bench.app.settings.keymap, Keymap::Explorer);
    assert_eq!(bench.browser().tab().mode, Mode::List);
    assert!(matches!(bench.browser().dialog, Some(Dialog::Settings)));

    bench.act(Action::Tab(TabAction::Mode(Mode::Columns)));
    publish(&mut bench, "macos");
    assert_eq!(bench.app.settings.keymap, Keymap::Finder);
    assert_eq!(bench.browser().tab().mode, Mode::Columns);

    // Le profil déjà en vigueur, choisi : il ne bouge plus.
    bench.act(Action::Pref(PrefAction::Behavior(Profile::Macos)));
    publish(&mut bench, "windows");
    assert_eq!(bench.app.settings.behavior, Profile::Macos);
    bench.act(Action::Pref(PrefAction::BehaviorDesktop));
    assert_eq!(bench.app.settings.behavior, Profile::Windows);
}

/// Avec le jeu du Finder, Entrée renomme ; dans un dialogue Ouvrir, elle
/// valide quand même (MLG-647).
#[test]
fn enter_renames_like_the_finder_but_never_in_a_file_dialog() {
    use crate::{behavior::Profile, chooser::Chooser};
    let mut bench = Bench::new();
    bench.app.settings = crate::config::Settings::default();
    bench.act(Action::Pref(PrefAction::Behavior(Profile::Macos)));
    bench.click("b.txt");
    let enter = |bench: &mut Bench| {
        let _ = bench.app.update(Message::Key {
            window: bench.id,
            key: iced::keyboard::Key::Named(iced::keyboard::key::Named::Enter),
            modifiers: Modifiers::empty(),
            captured: false,
        });
    };
    enter(&mut bench);
    assert!(matches!(
        bench.browser().dialog,
        Some(Dialog::Text {
            command: TextCommand::Rename,
            ..
        })
    ));
    bench.act(Action::Panel(PanelAction::Dismiss));

    let chooser = Chooser::new(hyprdesk_files::chooser::Ask::default(), None);
    let id = bench.id;
    bench.app.browsers.get_mut(&id).unwrap().chooser = Some(Box::new(chooser));
    enter(&mut bench);
    assert!(
        !bench
            .app
            .browsers
            .get(&id)
            .is_some_and(|b| matches!(b.dialog, Some(Dialog::Text { .. })))
    );
}

// ── Zoom ─────────────────────────────────────────────────────────────────

impl Bench {
    /// Dossier de `count` fichiers dans une vue de 800 × 600, défilée.
    fn long(mode: Mode, count: usize, offset: f32) -> Self {
        let mut bench = Self::new();
        for n in 0..count {
            std::fs::write(bench.folder.join(format!("f{n:04}.txt")), "").unwrap();
        }
        let folder = bench.folder.clone();
        let tab = bench.app.browsers.get_mut(&bench.id).unwrap().tab_mut();
        tab.mode = mode;
        fill(tab, &folder);
        tab.slot_mut().scroll = crate::browser::Viewport {
            offset,
            width: 800.,
            height: 600.,
        };
        bench
    }

    /// Ordonnée d'un élément à l'écran, d'après les tailles en vigueur.
    fn top(&self, index: usize) -> f32 {
        use crate::browser::{grid_columns, grid_pitch, list_pitch};
        let tab = self.browser().tab();
        let view = &tab.slot().scroll;
        let text = self.app.design.typography.body_size;
        let (icon, row) = self.app.sizes(tab);
        let (columns, pitch) = if tab.mode == Mode::Icons {
            (grid_columns(view.width, icon), grid_pitch(icon, text))
        } else {
            (1, list_pitch(row, text))
        };
        (index / columns) as f32 * pitch - view.offset
    }
}

#[test]
fn zoom_keys_resize_the_active_view_only() {
    let mut bench = Bench::long(Mode::Icons, 40, 0.);
    bench.key("+", Modifiers::CTRL);
    assert_eq!(bench.sizes(), (64., 21.));
    bench.key("-", Modifiers::CTRL);
    bench.key("-", Modifiers::CTRL);
    assert_eq!(bench.sizes().0, 48.);
    bench.key("0", Modifiers::CTRL);
    assert_eq!(bench.sizes().0, 56.);
    bench.act(Action::Tab(TabAction::Mode(Mode::List)));
    bench.key("=", Modifiers::CTRL);
    assert_eq!(bench.sizes(), (56., 26.));
    // Les Réglages ne bougent pas : c'est la taille de ce dossier.
    assert_eq!(bench.app.settings.row_size, 21.);
}

#[test]
fn zoom_keeps_the_chosen_entry_in_place() {
    use crate::zoom::Zoom;
    for mode in [Mode::Icons, Mode::List] {
        let mut bench = Bench::long(mode, 900, 4000.);
        // Un élément à l'écran, vers le milieu.
        let index = (0..900).find(|index| bench.top(*index) > 200.).unwrap();
        let before = bench.top(index);
        let tab = bench.app.browsers.get_mut(&bench.id).unwrap().tab_mut();
        tab.slot_mut().select(index, false, false);
        for _ in 0..4 {
            bench.act(Action::Tab(TabAction::Zoom(None, Zoom::Step(1))));
            assert!((bench.top(index) - before).abs() < 1., "{mode:?}");
        }
        bench.act(Action::Tab(TabAction::Zoom(None, Zoom::Reset)));
        assert!((bench.top(index) - before).abs() < 1., "{mode:?}");
    }
}

#[test]
fn zoom_never_scrolls_past_the_content() {
    use crate::zoom::Zoom;
    let mut bench = Bench::long(Mode::List, 60, 1400.);
    bench.act(Action::Tab(TabAction::Zoom(None, Zoom::Set(64.))));
    bench.act(Action::Tab(TabAction::Zoom(None, Zoom::Set(16.))));
    let len = bench.browser().tab().slot().entries.len();
    let offset = bench.browser().tab().slot().scroll.offset;
    assert!(offset >= 0. && bench.top(len) >= 590., "{offset}");
    // Un dossier qui tient à l'écran ne défile pas.
    let mut short = Bench::long(Mode::List, 0, 0.);
    short.act(Action::Tab(TabAction::Zoom(None, Zoom::Step(1))));
    assert_eq!(short.browser().tab().slot().scroll.offset, 0.);
}

#[test]
fn zoom_of_the_gallery_needs_a_picture() {
    let mut bench = Bench::long(Mode::Gallery, 3, 0.);
    bench.key("+", Modifiers::CTRL);
    assert_eq!(bench.browser().tab().magnifier.zoom, 1.);
    let path = bench.folder.join("a.txt");
    let tab = bench.app.browsers.get_mut(&bench.id).unwrap().tab_mut();
    tab.preview = Some((
        path,
        Ok(crate::preview::Preview::Image {
            handle: iced::widget::image::Handle::from_rgba(1, 1, vec![0; 4]),
            dimensions: (1, 1),
        }),
    ));
    bench.key("+", Modifiers::CTRL);
    assert_eq!(bench.browser().tab().magnifier.zoom, 1.25);
    // Ni la grille ni la liste n'ont bougé ; un autre fichier repart ajusté.
    assert_eq!(bench.sizes(), (56., 21.));
    bench.click("b.txt");
    assert_eq!(bench.browser().tab().magnifier.zoom, 1.);
}

// MLG-732 : Informations en onglets.

#[test]
fn get_info_opens_on_general_and_shows_only_the_tabs_that_apply() {
    use crate::{browser::InfoAction, info::Page};
    let info = |action| Action::Panel(PanelAction::Info(action));
    let mut bench = Bench::new();
    bench.click("a.txt");
    bench.act(Action::Panel(PanelAction::Properties));
    let pages = crate::app::info_pages(bench.browser());
    assert_eq!(
        pages,
        vec![
            Page::General,
            Page::Permissions,
            Page::Compression,
            Page::Backup
        ],
        "un fichier seul n'a pas d'onglet Contenu"
    );
    assert_eq!(crate::app::info_page(bench.browser()), Page::General);
    let path = bench.folder.join("a.txt");
    assert_eq!(bench.browser().info.paths, vec![path.clone()]);

    // Droits : une case bascule un bit, Rétablir rend ceux du fichier.
    bench.act(info(InfoAction::Page(Page::Permissions)));
    assert_eq!(crate::app::info_page(bench.browser()), Page::Permissions);
    let original = bench.browser().info.original;
    bench.act(info(InfoAction::Toggle(0o002)));
    assert_eq!(bench.browser().info.mode, original ^ 0o002);
    assert!(bench.browser().info.changed());
    bench.act(info(InfoAction::ResetMode));
    assert_eq!(bench.browser().info.mode, original);
    assert!(!bench.browser().info.changed());

    // Rouvertes, les Informations repartent de Général.
    bench.act(Action::Panel(PanelAction::Dismiss));
    bench.click("sub");
    bench.act(Action::Panel(PanelAction::Properties));
    assert_eq!(crate::app::info_page(bench.browser()), Page::General);
    assert!(crate::app::info_pages(bench.browser()).contains(&Page::Contents));
}

#[test]
fn get_info_permissions_apply_to_the_file() {
    use std::os::unix::fs::PermissionsExt;
    let mut bench = Bench::new();
    bench.click("a.txt");
    bench.act(Action::Panel(PanelAction::Properties));
    let path = bench.folder.join("a.txt");
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o644)).unwrap();
    let done = crate::info::apply_mode(
        std::slice::from_ref(&path),
        0o600,
        false,
        &scout_fs::Signal::default(),
    );
    assert_eq!(done.changed, 1);
    let _ = bench.app.update(Message::InfoDone {
        window: bench.id,
        result: Ok("1".into()),
    });
    let info = &bench.browser().info;
    assert_eq!((info.original, info.mode), (0o600, 0o600), "droits relus");
    assert!(matches!(info.message, Some(Ok(_))));
}

// Tri et filtre par type depuis la barre d'outils (vue Icônes comprise).

/// Rend au dernier chargement de l'onglet la liste du dossier, comme le
/// ferait la tâche de lecture.
fn deliver(bench: &mut Bench) {
    let generation = bench.browser().tab().slot().generation;
    let listing = scout_fs::list(
        &Place::Local(bench.folder.clone()),
        false,
        Sort::Name,
        false,
        &Cancel::default(),
        None,
    );
    let _ = bench.app.update(Message::Loaded {
        window: bench.id,
        tab: TAB,
        slot: 0,
        generation,
        result: listing,
    });
}

#[test]
fn the_type_filter_keeps_only_that_kind_and_toggles_off() {
    use crate::model::Kind;
    let mut bench = Bench::new();
    bench.act(Action::Tab(TabAction::Mode(Mode::Icons)));
    bench.act(Action::Tab(TabAction::ViewMenu));
    assert!(matches!(
        bench.browser().dialog,
        Some(Dialog::Context {
            menu: Menu::View,
            ..
        })
    ));
    bench.act(Action::Tab(TabAction::Filter(Some(Kind::Directory))));
    assert!(bench.browser().dialog.is_none(), "le choix ferme le menu");
    assert_eq!(bench.browser().tab().filter, Some(Kind::Directory));
    deliver(&mut bench);
    let entries = &bench.browser().tab().slot().entries;
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].path, bench.folder.join("sub"));
    // Le même choix retire le filtre ; tout revient au chargement suivant.
    bench.act(Action::Tab(TabAction::Filter(Some(Kind::Directory))));
    assert_eq!(bench.browser().tab().filter, None);
    deliver(&mut bench);
    assert_eq!(bench.browser().tab().slot().entries.len(), FILES.len() + 1);
}

#[test]
fn the_type_filter_falls_when_the_folder_changes() {
    use crate::model::Kind;
    let mut bench = Bench::new();
    bench.act(Action::Tab(TabAction::Filter(Some(Kind::Text))));
    bench.act(Action::Nav(NavAction::Reload));
    assert_eq!(
        bench.browser().tab().filter,
        Some(Kind::Text),
        "relire le même dossier garde le filtre"
    );
    let sub = bench.folder.join("sub");
    bench.act(Action::Nav(NavAction::Navigate(
        crate::browser::Route::Local(sub),
    )));
    assert_eq!(bench.browser().tab().filter, None);
}

#[test]
fn the_other_files_filter_also_takes_special_files() {
    use crate::model::Kind;
    assert!(Kind::File.admits(Kind::Special));
    assert!(Kind::File.admits(Kind::File));
    assert!(!Kind::Image.admits(Kind::File));
    assert!(!Kind::File.admits(Kind::Directory));
}

// ── Vue de chaque dossier ────────────────────────────────────────────────

impl Bench {
    fn tab_mut(&mut self) -> &mut Tab {
        self.app.browsers.get_mut(&self.id).unwrap().tab_mut()
    }

    fn sizes(&self) -> (f32, f32) {
        self.app.sizes(self.browser().tab())
    }

    fn go(&mut self, path: &Path) {
        let route = crate::browser::Route::Local(path.to_owned());
        self.act(Action::Nav(NavAction::Navigate(route)));
    }

    /// Mode, tri et sens de l'onglet actif.
    fn look(&self) -> (Mode, Sort, bool) {
        let tab = self.browser().tab();
        (tab.mode, tab.sort, tab.descending)
    }
}

const PLAIN: (Mode, Sort, bool) = (Mode::Icons, Sort::Name, false);

#[test]
fn each_folder_comes_back_as_it_was_left() {
    use crate::zoom::Zoom;
    let mut bench = Bench::new();
    let (work, sub) = (bench.folder.clone(), bench.folder.join("sub"));
    bench.act(Action::Tab(TabAction::Mode(Mode::Gallery)));
    bench.act(Action::Tab(TabAction::Mode(Mode::List)));
    bench.act(Action::Tab(TabAction::Sort(Sort::Modified)));
    bench.act(Action::Tab(TabAction::Sort(Sort::Modified)));
    bench.act(Action::Tab(TabAction::Zoom(None, Zoom::Set(40.))));
    let left = (Mode::List, Sort::Modified, true);
    assert_eq!(bench.look(), left);

    bench.go(&sub);
    assert_eq!(bench.look(), PLAIN, "jamais réglé : la vue par défaut");
    assert_eq!(bench.sizes(), (56., 21.));
    bench.act(Action::Tab(TabAction::Sort(Sort::Size)));

    bench.act(Action::Nav(NavAction::Back));
    assert_eq!(bench.look(), left);
    assert_eq!(bench.sizes(), (56., 40.));
    bench.act(Action::Nav(NavAction::Forward));
    assert_eq!(bench.look(), (Mode::Icons, Sort::Size, false));

    // Un onglet neuf aussi, et le tri seul n'a pas figé la vue de `sub`.
    bench.app.settings.default_mode = Mode::List;
    bench.act(Action::Tab(TabAction::NewTab));
    bench.go(&sub);
    assert_eq!(bench.look(), (Mode::List, Sort::Size, false));
    bench.go(&work);
    bench.act(Action::Tab(TabAction::DuplicateTab));
    assert_eq!(bench.look(), left);
}

#[test]
fn columns_stay_while_browsing_what_they_show() {
    let mut bench = Bench::new();
    let (work, sub) = (bench.folder.clone(), bench.folder.join("sub"));
    bench.act(Action::Tab(TabAction::Mode(Mode::Columns)));
    // Choisir un dossier ouvre sa colonne ; trier vaut pour celui de départ.
    bench.click("sub");
    assert_eq!(bench.browser().tab().slots.len(), 2);
    bench.act(Action::Tab(TabAction::Sort(Sort::Size)));
    bench.act(Action::Nav(NavAction::Parent));
    assert_eq!(bench.look(), (Mode::Columns, Sort::Size, false));
    assert!(bench.app.views.get(&work).is_some());
    assert!(bench.app.views.get(&sub).is_none());
    bench.go(&sub);
    assert_eq!(bench.look(), (Mode::Columns, Sort::Size, false));
    // Ailleurs, la vue par défaut.
    let home = bench.app.roots.home.clone();
    bench.go(&home);
    assert_eq!(bench.look(), PLAIN);
}

#[test]
fn a_search_keeps_the_view_of_its_folder_and_records_nothing() {
    let mut bench = Bench::new();
    bench.act(Action::Tab(TabAction::Sort(Sort::Type)));
    bench.act(Action::Nav(NavAction::Navigate(
        crate::browser::Route::Search(
            bench.folder.clone(),
            "a".into(),
            crate::plugins::SearchBackend::Direct,
        ),
    )));
    assert_eq!(bench.look(), (Mode::List, Sort::Type, false));
    bench.act(Action::Tab(TabAction::Mode(Mode::Gallery)));
    assert_eq!(bench.app.views.len(), 1);
    assert_eq!(bench.app.views.get(&bench.folder).unwrap().mode, None);
}

#[test]
fn the_view_of_a_folder_can_be_reset_forgotten_or_not_kept_at_all() {
    use crate::zoom::Zoom;
    let mut bench = Bench::new();
    let (work, sub) = (bench.folder.clone(), bench.folder.join("sub"));
    bench.act(Action::Tab(TabAction::Mode(Mode::Gallery)));
    bench.act(Action::Tab(TabAction::Sort(Sort::Size)));
    assert!(bench.app.view_kept(bench.browser().tab()));
    bench.act(Action::Tab(TabAction::ForgetView));
    assert_eq!(bench.look(), PLAIN);
    assert_eq!(bench.app.views.len(), 0);

    bench.act(Action::Tab(TabAction::Mode(Mode::List)));
    bench.act(Action::Tab(TabAction::Zoom(None, Zoom::Set(40.))));
    bench.act(Action::Pref(PrefAction::ForgetViews));
    assert_eq!(bench.app.views.len(), 0);
    assert_eq!(bench.sizes(), (56., 21.));

    // Sans mémoire : l'onglet garde sa vue d'un dossier à l'autre, et le
    // zoom vaut partout, comme avant.
    bench.act(Action::Pref(PrefAction::RememberViews(false)));
    bench.act(Action::Tab(TabAction::Mode(Mode::Gallery)));
    bench.act(Action::Tab(TabAction::Mode(Mode::List)));
    bench.act(Action::Tab(TabAction::Zoom(None, Zoom::Set(32.))));
    bench.go(&sub);
    assert_eq!(bench.look().0, Mode::List);
    assert_eq!(bench.app.settings.row_size, 32.);
    bench.go(&work);
    assert_eq!(bench.app.views.len(), 0);
}

#[test]
fn a_file_dialog_neither_records_nor_changes_the_view() {
    use crate::chooser::Chooser;
    let mut bench = Bench::new();
    let sub = bench.folder.join("sub");
    let chooser = Chooser::new(hyprdesk_files::chooser::Ask::default(), None);
    let id = bench.id;
    bench.app.browsers.get_mut(&id).unwrap().chooser = Some(Box::new(chooser));
    bench.act(Action::Tab(TabAction::Mode(Mode::Icons)));
    bench.act(Action::Tab(TabAction::Mode(Mode::List)));
    bench.act(Action::Tab(TabAction::Sort(Sort::Modified)));
    bench.go(&sub);
    assert_eq!(bench.look(), (Mode::List, Sort::Modified, false));
    assert_eq!(bench.app.views.len(), 0);
}

#[test]
fn a_chosen_view_outlives_a_change_of_profile() {
    use crate::behavior::Profile;
    let mut bench = Bench::new();
    bench.app.settings = crate::config::Settings::default();
    bench.act(Action::Tab(TabAction::Mode(Mode::Icons)));
    bench.act(Action::Pref(PrefAction::Behavior(Profile::Windows)));
    assert_eq!(bench.app.settings.default_mode, Mode::List);
    assert_eq!(bench.look().0, Mode::Icons);
}

#[test]
fn a_renamed_folder_keeps_its_view() {
    let mut bench = Bench::new();
    let (sub, next) = (bench.folder.join("sub"), bench.folder.join("next"));
    bench.go(&sub);
    bench.act(Action::Tab(TabAction::Sort(Sort::Size)));
    std::fs::rename(&sub, &next).unwrap();
    let step = crate::operations::Step::capture(next.clone(), Some(sub.clone())).unwrap();
    let outcome = crate::operations::Outcome {
        undo: vec![step],
        ..Default::default()
    };
    let _ = bench.app.update(Message::JobDone(1, outcome));
    assert!(bench.app.views.get(&sub).is_none());
    bench.go(&next);
    assert_eq!(bench.look(), (Mode::Icons, Sort::Size, false));
}

/// Clic droit sur un volume : son menu, sa capacité, puis le panneau des
/// partitions ; un partage réseau n'y a pas droit (MLG-787).
#[test]
fn volume_menu_opens_the_partition_panel() {
    use crate::browser::{DiskAction, VolumeMenu};
    use hyprdesk_partitions::{espace::Espace, panneau::Cible};
    let mut bench = Bench::new();
    bench.pointer(PointerEvent::RightPress(Point::new(90., 400.)));
    let mount = PathBuf::from("/run/media/user/Data");
    bench.act(Action::Disk(DiskAction::Menu(VolumeMenu::mount(
        "Data".into(),
        mount.clone(),
    ))));
    assert!(matches!(
        bench.browser().dialog,
        Some(Dialog::Context { at, menu: Menu::Volume }) if at == Point::new(90., 400.)
    ));
    let space = Espace {
        total: 10,
        occupe: 4,
        libre: 6,
    };
    let _ = bench.app.update(Message::VolumeSpace(
        bench.id,
        "/elsewhere".into(),
        Some(space),
    ));
    let shown = |bench: &Bench| bench.browser().volume_menu.as_ref().unwrap().space;
    assert_eq!(shown(&bench), None, "answer for another volume");
    let _ = bench
        .app
        .update(Message::VolumeSpace(bench.id, mount.clone(), Some(space)));
    assert_eq!(shown(&bench), Some(space));
    bench.act(Action::Disk(DiskAction::Panel(Cible::Montage(mount), None)));
    assert!(matches!(bench.browser().dialog, Some(Dialog::Disk(_))));
    bench.act(Action::Panel(PanelAction::Dismiss));
    assert!(bench.browser().dialog.is_none());
}
