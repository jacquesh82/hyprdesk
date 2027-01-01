//! Colonnes de détail de la vue Liste (MLG-577) : lesquelles se montrent,
//! dans quel ordre, à quelle largeur. Le nom, toujours là, prend la place
//! qui reste.
//!
//! Le choix est un réglage (`config.json`), commun à toutes les fenêtres.

use crate::model::{Entry, Kind, Sort};
use serde::{Deserialize, Serialize};
use std::{collections::HashMap, path::Path, sync::OnceLock};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Column {
    /// Le dossier de l'élément ; ne sert qu'où ils viennent de plusieurs
    /// (`Place::scattered`, MLG-788).
    Location,
    Size,
    Type,
    Modified,
    Permissions,
    Owner,
}

impl Column {
    pub const ALL: [Self; 6] = [
        Self::Location,
        Self::Size,
        Self::Type,
        Self::Modified,
        Self::Permissions,
        Self::Owner,
    ];

    /// Largeur du contenu de la colonne, sans l'écart qui la précède.
    pub fn default_width(self) -> f32 {
        match self {
            Self::Location => 300.,
            Self::Size => 72.,
            Self::Type => 75.,
            Self::Modified => 130.,
            Self::Permissions => 88.,
            Self::Owner => 84.,
        }
    }

    /// Visible au premier lancement : les colonnes d'avant MLG-577, et
    /// l'emplacement.
    fn shown_by_default(self) -> bool {
        matches!(
            self,
            Self::Location | Self::Size | Self::Type | Self::Modified
        )
    }

    /// Le tri que donne un clic sur son en-tête, s'il y en a un.
    pub fn sort(self) -> Option<Sort> {
        match self {
            Self::Location => Some(Sort::Location),
            Self::Size => Some(Sort::Size),
            Self::Type => Some(Sort::Type),
            Self::Modified => Some(Sort::Modified),
            Self::Permissions | Self::Owner => None,
        }
    }

    /// Libellé anglais, traduit par `Lang::get`.
    pub fn label(self) -> &'static str {
        match self {
            Self::Location => "Location",
            Self::Size => "Size",
            Self::Type => "Type",
            Self::Modified => "Modified",
            Self::Permissions => "Permissions",
            Self::Owner => "Owner",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct ListColumn {
    pub column: Column,
    pub visible: bool,
    pub width: f32,
}

/// Les colonnes de détail, dans leur ordre d'affichage.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct ListColumns(pub Vec<ListColumn>);

impl Default for ListColumns {
    fn default() -> Self {
        Self(
            Column::ALL
                .into_iter()
                .map(|column| ListColumn {
                    column,
                    visible: column.shown_by_default(),
                    width: column.default_width(),
                })
                .collect(),
        )
    }
}

impl ListColumns {
    /// Bornes d'une largeur glissée ou relue.
    pub const MIN_WIDTH: f32 = 40.;
    pub const MAX_WIDTH: f32 = 420.;
    /// Écart avant chaque colonne ; dans l'en-tête, c'est la poignée qui
    /// redimensionne la colonne qui la suit.
    pub const GAP: f32 = 8.;
    /// Largeur que garde le nom : en deçà, les colonnes de droite se
    /// replient.
    pub const MIN_NAME: f32 = 190.;
    /// Largeur jusqu'où l'emplacement se serre avant que les colonnes de
    /// droite se replient.
    pub const MIN_LOCATION: f32 = 120.;

    /// Relu du disque : doublons retirés, colonnes manquantes ajoutées
    /// (masquées, sauf l'emplacement, en tête), largeurs ramenées dans leurs bornes.
    pub fn normalize(&mut self) {
        let mut seen = Vec::new();
        self.0.retain(|item| {
            let fresh = !seen.contains(&item.column);
            seen.push(item.column);
            fresh
        });
        for column in Column::ALL {
            if !seen.contains(&column) {
                let location = column == Column::Location;
                let at = if location { 0 } else { self.0.len() };
                self.0.insert(
                    at,
                    ListColumn {
                        column,
                        visible: location,
                        width: column.default_width(),
                    },
                );
            }
        }
        for item in &mut self.0 {
            item.width = clamp_width(item.width, item.column);
        }
    }

    pub fn get(&self, column: Column) -> Option<&ListColumn> {
        self.0.iter().find(|item| item.column == column)
    }

    fn get_mut(&mut self, column: Column) -> Option<&mut ListColumn> {
        self.0.iter_mut().find(|item| item.column == column)
    }

    #[cfg(test)]
    pub fn visible(&self, column: Column) -> bool {
        self.get(column).is_some_and(|item| item.visible)
    }

    pub fn width(&self, column: Column) -> f32 {
        self.get(column)
            .map_or(column.default_width(), |item| item.width)
    }

    pub fn toggle(&mut self, column: Column) {
        if let Some(item) = self.get_mut(column) {
            item.visible = !item.visible;
        }
    }

    pub fn set_width(&mut self, column: Column, width: f32) {
        if let Some(item) = self.get_mut(column) {
            item.width = clamp_width(width, column);
        }
    }

    /// Les colonnes montrées pour une liste large de `width` : les visibles,
    /// dans l'ordre, tant que le nom garde `MIN_NAME`. Les suivantes se
    /// replient, même plus étroites : l'ordre reste celui choisi.
    ///
    /// L'emplacement ne se montre que si `scattered`, et se serre pour
    /// laisser leur place aux autres.
    pub fn shown(&self, width: f32, scattered: bool) -> Vec<(Column, f32)> {
        let mut room = width - Self::MIN_NAME;
        let mut shown = Vec::new();
        let visible = || {
            self.0
                .iter()
                .filter(move |item| item.visible && (scattered || item.column != Column::Location))
        };
        let others: f32 = visible()
            .filter(|item| item.column != Column::Location)
            .map(|item| item.width + Self::GAP)
            .sum();
        for item in visible() {
            let width = if item.column == Column::Location {
                let least = item.width.min(Self::MIN_LOCATION);
                (room - others - Self::GAP).clamp(least, item.width)
            } else {
                item.width
            };
            let needed = width + Self::GAP;
            if needed > room {
                break;
            }
            room -= needed;
            shown.push((item.column, width));
        }
        shown
    }

    pub fn is_default(&self) -> bool {
        *self == Self::default()
    }
}

fn clamp_width(width: f32, column: Column) -> f32 {
    if width.is_finite() {
        width.clamp(ListColumns::MIN_WIDTH, ListColumns::MAX_WIDTH)
    } else {
        column.default_width()
    }
}

/// Colonne redimensionnée par glissé : la largeur suit le pointeur.
#[derive(Debug, Clone, Copy)]
pub struct ColumnGrab {
    pub column: Column,
    /// Abscisse de l'appui, dans la fenêtre.
    pub origin: f32,
    /// Largeur à l'appui.
    pub start: f32,
}

impl ColumnGrab {
    /// Les colonnes de détail sont calées à droite : la poignée est leur
    /// bord gauche, tirer vers la gauche les élargit.
    pub fn width_at(&self, x: f32) -> f32 {
        self.start + (self.origin - x)
    }
}

/// Le dossier où se trouve l'élément, `~` pour le dossier personnel ; celui
/// d'origine pour un élément de la corbeille.
pub fn location(entry: &Entry, home: &Path) -> String {
    let folder = match &entry.trash {
        Some(item) => item.original_parent.as_path(),
        None => entry.path.parent().unwrap_or(&entry.path),
    };
    match folder.strip_prefix(home) {
        Ok(rest) if rest.as_os_str().is_empty() => "~".into(),
        Ok(rest) => format!("~/{}", rest.display()),
        Err(_) => folder.display().to_string(),
    }
}

/// Droits à la façon de `ls -l` : `drwxr-xr-x`.
pub fn permissions(entry: &Entry) -> String {
    let mode = entry.mode;
    let mut out = String::with_capacity(10);
    out.push(if entry.link {
        'l'
    } else {
        match entry.kind {
            Kind::Directory => 'd',
            Kind::Special => '?',
            _ => '-',
        }
    });
    let special = [(0o4000, 's', 'S'), (0o2000, 's', 'S'), (0o1000, 't', 'T')];
    for (who, (bit, on, off)) in special.into_iter().enumerate() {
        let shift = 6 - 3 * who as u32;
        let bits = (mode >> shift) & 0o7;
        out.push(if bits & 0o4 != 0 { 'r' } else { '-' });
        out.push(if bits & 0o2 != 0 { 'w' } else { '-' });
        let exec = bits & 0o1 != 0;
        out.push(match (mode & bit != 0, exec) {
            (true, true) => on,
            (true, false) => off,
            (false, true) => 'x',
            (false, false) => '-',
        });
    }
    out
}

/// Nom du propriétaire, lu une fois dans `/etc/passwd` ; le numéro sinon
/// (comptes d'annuaire, fichiers d'un autre système).
pub fn owner(uid: u32) -> String {
    static USERS: OnceLock<HashMap<u32, String>> = OnceLock::new();
    USERS
        .get_or_init(|| {
            std::fs::read_to_string("/etc/passwd")
                .map(|content| parse_passwd(&content))
                .unwrap_or_default()
        })
        .get(&uid)
        .cloned()
        .unwrap_or_else(|| uid.to_string())
}

fn parse_passwd(content: &str) -> HashMap<u32, String> {
    let mut users = HashMap::new();
    for line in content.lines() {
        let mut fields = line.split(':');
        if let (Some(name), Some(_), Some(uid)) = (fields.next(), fields.next(), fields.next())
            && !name.is_empty()
            && let Ok(uid) = uid.parse()
        {
            users.entry(uid).or_insert_with(|| name.to_owned());
        }
    }
    users
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(kind: Kind, mode: u32, link: bool) -> Entry {
        Entry {
            path: "/x".into(),
            name: "x".into(),
            label: "x".into(),
            kind,
            link,
            size: 0,
            modified: None,
            mode,
            uid: 0,
            gid: 0,
            trash: None,
        }
    }

    #[test]
    fn defaults_keep_the_former_columns() {
        let columns = ListColumns::default();
        let visible: Vec<_> = columns
            .0
            .iter()
            .filter(|item| item.visible)
            .map(|item| item.column)
            .collect();
        assert_eq!(
            visible,
            [
                Column::Location,
                Column::Size,
                Column::Type,
                Column::Modified
            ]
        );
        assert!(!columns.visible(Column::Permissions));
        assert!(!columns.visible(Column::Owner));
    }

    #[test]
    fn narrow_lists_fold_the_right_columns() {
        let columns = ListColumns::default();
        assert!(columns.shown(150., false).is_empty());
        let wide = columns.shown(1000., false);
        assert_eq!(wide.len(), 3);
        // Taille et Type tiennent, pas la date.
        let room = ListColumns::MIN_NAME + 72. + 75. + 2. * ListColumns::GAP;
        let middle: Vec<_> = columns
            .shown(room + 10., false)
            .iter()
            .map(|c| c.0)
            .collect();
        assert_eq!(middle, [Column::Size, Column::Type]);
    }

    #[test]
    fn location_shows_in_scattered_places_and_gives_way() {
        let columns = ListColumns::default();
        let at = |width| columns.shown(width, true);
        assert_eq!(at(1000.)[0], (Column::Location, 300.));
        assert_eq!(at(1000.).len(), 4);
        // Tout tient encore : c'est l'emplacement qui cède.
        let tight = at(650.);
        assert_eq!(tight.len(), 4);
        assert!(tight[0].1 < 300. && tight[0].1 >= ListColumns::MIN_LOCATION);
        // Trop étroit : il garde son minimum, la droite se replie.
        let narrow = at(420.);
        assert_eq!(narrow[0], (Column::Location, ListColumns::MIN_LOCATION));
        assert!(narrow.len() < 4);
    }

    #[test]
    fn older_settings_gain_the_location_first() {
        let mut columns = ListColumns::default();
        columns.0.remove(0);
        columns.normalize();
        assert!(columns.is_default());
        // Masqué par choix, il le reste.
        columns.toggle(Column::Location);
        columns.normalize();
        assert!(!columns.visible(Column::Location));
    }

    #[test]
    fn location_is_the_folder_from_home() {
        let mut entry = entry(Kind::File, 0, false);
        let home = Path::new("/home/u");
        for (path, expected) in [
            ("/home/u/a", "~"),
            ("/home/u/d/e/a", "~/d/e"),
            ("/home/user/a", "/home/user"),
            ("/a", "/"),
        ] {
            entry.path = path.into();
            assert_eq!(location(&entry, home), expected);
        }
    }

    #[test]
    fn location_sorts_by_folder_then_name() {
        use crate::model::{Place, sort};
        let mut entries: Vec<_> = ["/b/x", "/a/z", "/a/y"]
            .into_iter()
            .map(|path| {
                let mut entry = entry(Kind::File, 0, false);
                entry.path = path.into();
                entry.name = entry.path.file_name().unwrap().into();
                entry
            })
            .collect();
        sort(&mut entries, Sort::Location, false);
        let paths: Vec<_> = entries.iter().map(|e| e.path.to_str().unwrap()).collect();
        assert_eq!(paths, ["/a/y", "/a/z", "/b/x"]);
        assert!(Sort::choices(&Place::Recent).any(|sort| sort == Sort::Location));
        assert!(!Sort::choices(&Place::Local("/a".into())).any(|sort| sort == Sort::Location));
    }

    #[test]
    fn hidden_columns_take_no_room() {
        let mut columns = ListColumns::default();
        columns.toggle(Column::Size);
        columns.toggle(Column::Owner);
        let shown: Vec<_> = columns.shown(1000., false).iter().map(|c| c.0).collect();
        assert_eq!(shown, [Column::Type, Column::Modified, Column::Owner]);
        assert!(!columns.is_default());
    }

    #[test]
    fn widths_stay_in_bounds() {
        let mut columns = ListColumns::default();
        columns.set_width(Column::Size, 2.);
        assert_eq!(columns.width(Column::Size), ListColumns::MIN_WIDTH);
        columns.set_width(Column::Size, 5000.);
        assert_eq!(columns.width(Column::Size), ListColumns::MAX_WIDTH);
        columns.set_width(Column::Size, f32::NAN);
        assert_eq!(columns.width(Column::Size), 72.);
    }

    #[test]
    fn normalize_repairs_saved_lists() {
        let mut columns = ListColumns(vec![
            ListColumn {
                column: Column::Modified,
                visible: true,
                width: 9000.,
            },
            ListColumn {
                column: Column::Modified,
                visible: false,
                width: 100.,
            },
        ]);
        columns.normalize();
        assert_eq!(columns.0.len(), Column::ALL.len());
        // L'emplacement passe en tête, le reste garde son ordre.
        assert_eq!(columns.0[0].column, Column::Location);
        assert_eq!(columns.0[1].column, Column::Modified);
        assert!(columns.0[1].visible);
        assert_eq!(columns.0[1].width, ListColumns::MAX_WIDTH);
        assert!(!columns.visible(Column::Size));
    }

    #[test]
    fn saved_form_is_readable() {
        let json = serde_json::to_string(&ListColumns::default()).unwrap();
        assert!(json.starts_with(r#"[{"column":"location","visible":true"#));
        let back: ListColumns = serde_json::from_str(&json).unwrap();
        assert_eq!(back, ListColumns::default());
    }

    #[test]
    fn grab_widens_to_the_left() {
        let grab = ColumnGrab {
            column: Column::Size,
            origin: 500.,
            start: 72.,
        };
        assert_eq!(grab.width_at(450.), 122.);
        assert_eq!(grab.width_at(520.), 52.);
    }

    #[test]
    fn permissions_read_like_ls() {
        assert_eq!(
            permissions(&entry(Kind::Directory, 0o40755, false)),
            "drwxr-xr-x"
        );
        assert_eq!(
            permissions(&entry(Kind::File, 0o100644, false)),
            "-rw-r--r--"
        );
        assert_eq!(
            permissions(&entry(Kind::File, 0o104755, false)),
            "-rwsr-xr-x"
        );
        assert_eq!(
            permissions(&entry(Kind::Directory, 0o41777, false)),
            "drwxrwxrwt"
        );
        assert_eq!(
            permissions(&entry(Kind::File, 0o120777, true)),
            "lrwxrwxrwx"
        );
        assert_eq!(
            permissions(&entry(Kind::File, 0o102640, false)),
            "-rw-r-S---"
        );
    }

    #[test]
    fn passwd_maps_uids_to_names() {
        let users = parse_passwd(
            "root:x:0:0::/root:/bin/bash\n# commentaire\njacques:x:1000:1000::/home/jacques:/bin/bash\n:x:5:5\n",
        );
        assert_eq!(users.get(&0).map(String::as_str), Some("root"));
        assert_eq!(users.get(&1000).map(String::as_str), Some("jacques"));
        assert_eq!(users.len(), 2);
        assert_eq!(owner(4_000_000_000), "4000000000");
    }
}
