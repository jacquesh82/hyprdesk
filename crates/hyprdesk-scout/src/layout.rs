//! Disposition de la fenêtre : où vont les blocs autour des fichiers, et
//! dans quel ordre la barre latérale range ses sections (MLG-563).
//!
//! Les fichiers restent au centre. Les barres (outils, état) se placent en
//! haut ou en bas ; les colonnes (barre latérale, inspecteur) à gauche ou à
//! droite. La disposition est recomposée par glisser-déposer dans le mode
//! « Disposition » des Réglages, et mémorisée dans `config.json`.

use serde::{Deserialize, Serialize};

/// Un bloc de la fenêtre qui se déplace.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Block {
    Toolbar,
    Sidebar,
    Inspector,
    /// Barre de chemin (et opérations en cours). Nom gardé de quand elle
    /// portait aussi la ligne d'état : il est écrit dans `config.json`.
    Footer,
    /// Ligne d'état (MLG-585), bloc à part depuis MLG-591.
    Status,
}

impl Block {
    pub const ALL: [Self; 5] = [
        Self::Toolbar,
        Self::Sidebar,
        Self::Inspector,
        Self::Footer,
        Self::Status,
    ];

    /// Une barre se pose en haut ou en bas ; une colonne à gauche ou à
    /// droite.
    pub fn horizontal(self) -> bool {
        matches!(self, Self::Toolbar | Self::Footer | Self::Status)
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Toolbar => "Toolbar",
            Self::Sidebar => "Sidebar",
            Self::Inspector => "Inspector",
            Self::Footer => "Path bar",
            Self::Status => "Status bar",
        }
    }

    pub fn glyph(self) -> &'static str {
        match self {
            Self::Toolbar => "dots",
            Self::Sidebar => "sidebar",
            Self::Inspector => "info",
            Self::Footer => "path",
            Self::Status => "list",
        }
    }

    fn fits(self, edge: Edge) -> bool {
        self.horizontal() == edge.horizontal()
    }
}

/// Bord de la fenêtre qui reçoit des blocs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Edge {
    Top,
    Bottom,
    Left,
    Right,
}

impl Edge {
    pub const ALL: [Self; 4] = [Self::Top, Self::Bottom, Self::Left, Self::Right];

    /// Le haut et le bas empilent des barres.
    pub fn horizontal(self) -> bool {
        matches!(self, Self::Top | Self::Bottom)
    }
}

/// Sections de la barre latérale. Leur rang est celui de
/// `Browser::sidebar_sections` (ouverte ou repliée).
pub const SECTIONS: usize = 6;

pub fn section_label(section: usize) -> &'static str {
    match section {
        0 => "Favorites",
        1 => "Locations",
        2 => "Smart folders",
        3 => "Tags",
        4 => "Network",
        _ => "Removable devices",
    }
}

/// Ce qui se glisse en mode Disposition.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Piece {
    Block(Block),
    Section(usize),
}

/// Où se dépose ce qui est glissé : à un rang d'un bord, ou à un rang de
/// la liste des sections.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Spot {
    Edge(Edge, usize),
    Section(usize),
}

impl Piece {
    /// Ce bloc peut-il aller là ?
    pub fn accepts(self, spot: Spot) -> bool {
        match (self, spot) {
            (Self::Block(block), Spot::Edge(edge, _)) => block.fits(edge),
            (Self::Section(_), Spot::Section(_)) => true,
            _ => false,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Layout {
    /// De haut en bas.
    pub top: Vec<Block>,
    /// De haut en bas.
    pub bottom: Vec<Block>,
    /// De gauche à droite.
    pub left: Vec<Block>,
    /// De gauche à droite.
    pub right: Vec<Block>,
    /// Ordre des sections de la barre latérale, de haut en bas.
    pub sections: Vec<usize>,
}

impl Default for Layout {
    fn default() -> Self {
        Self {
            top: vec![Block::Toolbar],
            bottom: vec![Block::Footer, Block::Status],
            left: vec![Block::Sidebar],
            right: vec![Block::Inspector],
            // L'ordre d'avant la disposition : favoris, réseau, supports
            // amovibles, emplacements, dossiers intelligents, étiquettes.
            sections: vec![0, 4, 5, 1, 2, 3],
        }
    }
}

impl Layout {
    pub fn edge(&self, edge: Edge) -> &[Block] {
        match edge {
            Edge::Top => &self.top,
            Edge::Bottom => &self.bottom,
            Edge::Left => &self.left,
            Edge::Right => &self.right,
        }
    }

    fn edge_mut(&mut self, edge: Edge) -> &mut Vec<Block> {
        match edge {
            Edge::Top => &mut self.top,
            Edge::Bottom => &mut self.bottom,
            Edge::Left => &mut self.left,
            Edge::Right => &mut self.right,
        }
    }

    /// Où est ce bloc : son bord et son rang.
    pub fn find(&self, block: Block) -> Option<(Edge, usize)> {
        Edge::ALL.into_iter().find_map(|edge| {
            self.edge(edge)
                .iter()
                .position(|b| *b == block)
                .map(|index| (edge, index))
        })
    }

    /// Une disposition lue d'un fichier, remise d'aplomb : chaque bloc une
    /// fois, sur un bord qui lui convient ; chaque section une fois. Un bloc
    /// manquant ou mal placé reprend sa place par défaut.
    pub fn normalize(&mut self) {
        let default = Self::default();
        let mut seen = Vec::new();
        for edge in Edge::ALL {
            self.edge_mut(edge).retain(|block| {
                let keep = block.fits(edge) && !seen.contains(block);
                if keep {
                    seen.push(*block);
                }
                keep
            });
        }
        for block in Block::ALL {
            if seen.contains(&block) {
                continue;
            }
            // La ligne d'état sortie de la barre de chemin (MLG-591) : juste
            // après elle, où qu'elle soit, pour qu'une disposition d'avant
            // reste telle qu'on la voyait.
            if block == Block::Status
                && let Some((edge, index)) = self.find(Block::Footer)
            {
                self.edge_mut(edge).insert(index + 1, block);
                continue;
            }
            if let Some((edge, index)) = default.find(block) {
                let list = self.edge_mut(edge);
                let index = index.min(list.len());
                list.insert(index, block);
            }
        }
        let mut sections = Vec::new();
        for section in std::mem::take(&mut self.sections) {
            if section < SECTIONS && !sections.contains(&section) {
                sections.push(section);
            }
        }
        for section in default.sections {
            if !sections.contains(&section) {
                sections.push(section);
            }
        }
        self.sections = sections;
    }

    /// Dépose `piece` à `spot`. Le rang compte avant le retrait : déposer un
    /// bloc juste avant ou juste après lui-même ne change rien. Faux si le
    /// dépôt n'est pas permis ou ne change rien.
    pub fn place(&mut self, piece: Piece, spot: Spot) -> bool {
        if !piece.accepts(spot) {
            return false;
        }
        let before = self.clone();
        match (piece, spot) {
            (Piece::Block(block), Spot::Edge(edge, index)) => {
                let Some((from, at)) = self.find(block) else {
                    return false;
                };
                self.edge_mut(from).remove(at);
                let index = if from == edge && at < index {
                    index - 1
                } else {
                    index
                };
                let list = self.edge_mut(edge);
                let index = index.min(list.len());
                list.insert(index, block);
            }
            (Piece::Section(section), Spot::Section(index)) => {
                let Some(at) = self.sections.iter().position(|s| *s == section) else {
                    return false;
                };
                self.sections.remove(at);
                let index = if at < index { index - 1 } else { index };
                let index = index.min(self.sections.len());
                self.sections.insert(index, section);
            }
            _ => return false,
        }
        *self != before
    }
}

/// Mode Disposition d'une fenêtre, et ce qui y est glissé.
#[derive(Debug, Clone, Default)]
pub struct Arrange {
    pub grab: Option<Grab>,
}

#[derive(Debug, Clone)]
pub struct Grab {
    pub piece: Piece,
    pub origin: iced::Point,
    pub at: iced::Point,
    /// Le pointeur a assez bougé : les emplacements de dépôt s'affichent.
    pub active: bool,
    /// Emplacement survolé.
    pub target: Option<Spot>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_is_normal() {
        let mut layout = Layout::default();
        layout.normalize();
        assert_eq!(layout, Layout::default());
    }

    #[test]
    fn normalize_repairs_a_broken_file() {
        let mut layout: Layout = serde_json::from_str(
            r#"{"top":["sidebar","toolbar","toolbar"],"left":[],"right":["footer"],"sections":[3,3,9,1]}"#,
        )
        .unwrap();
        layout.normalize();
        assert_eq!(layout.top, vec![Block::Toolbar]);
        assert_eq!(layout.bottom, vec![Block::Footer, Block::Status]);
        assert_eq!(layout.left, vec![Block::Sidebar]);
        assert_eq!(layout.right, vec![Block::Inspector]);
        assert_eq!(layout.sections, vec![3, 1, 0, 4, 5, 2]);
    }

    #[test]
    fn missing_field_keeps_default() {
        let mut layout: Layout = serde_json::from_str(r#"{"top":[]}"#).unwrap();
        layout.normalize();
        assert_eq!(layout.top, vec![Block::Toolbar]);
        assert_eq!(layout.bottom, vec![Block::Footer, Block::Status]);
    }

    #[test]
    fn status_bar_follows_the_path_bar_of_an_older_layout() {
        // Disposition d'avant MLG-591 : la barre de chemin en haut, sous les
        // outils ; la ligne d'état y était, elle y reste.
        let mut layout: Layout =
            serde_json::from_str(r#"{"top":["toolbar","footer"],"bottom":[]}"#).unwrap();
        layout.normalize();
        assert_eq!(
            layout.top,
            vec![Block::Toolbar, Block::Footer, Block::Status]
        );
        assert!(layout.bottom.is_empty());
        // Puis elle se déplace seule.
        assert!(layout.place(Piece::Block(Block::Status), Spot::Edge(Edge::Bottom, 0)));
        assert_eq!(layout.top, vec![Block::Toolbar, Block::Footer]);
        assert_eq!(layout.bottom, vec![Block::Status]);
        let mut again = layout.clone();
        again.normalize();
        assert_eq!(again, layout);
    }

    #[test]
    fn move_toolbar_to_bottom() {
        let mut layout = Layout::default();
        assert!(layout.place(Piece::Block(Block::Toolbar), Spot::Edge(Edge::Bottom, 1)));
        assert!(layout.top.is_empty());
        assert_eq!(
            layout.bottom,
            vec![Block::Footer, Block::Toolbar, Block::Status]
        );
        assert!(layout.place(Piece::Block(Block::Toolbar), Spot::Edge(Edge::Bottom, 0)));
        assert_eq!(
            layout.bottom,
            vec![Block::Toolbar, Block::Footer, Block::Status]
        );
    }

    #[test]
    fn columns_only_on_sides() {
        let mut layout = Layout::default();
        assert!(!layout.place(Piece::Block(Block::Sidebar), Spot::Edge(Edge::Top, 0)));
        assert!(!layout.place(Piece::Block(Block::Footer), Spot::Edge(Edge::Left, 0)));
        assert!(layout.place(Piece::Block(Block::Sidebar), Spot::Edge(Edge::Right, 1)));
        assert!(layout.left.is_empty());
        assert_eq!(layout.right, vec![Block::Inspector, Block::Sidebar]);
    }

    #[test]
    fn dropping_next_to_itself_changes_nothing() {
        let mut layout = Layout::default();
        assert!(!layout.place(Piece::Block(Block::Toolbar), Spot::Edge(Edge::Top, 0)));
        assert!(!layout.place(Piece::Block(Block::Toolbar), Spot::Edge(Edge::Top, 1)));
        assert!(!layout.place(Piece::Section(0), Spot::Section(1)));
    }

    #[test]
    fn reorder_sections() {
        let mut layout = Layout::default();
        // Les étiquettes (3), dernières, montent en tête.
        assert!(layout.place(Piece::Section(3), Spot::Section(0)));
        assert_eq!(layout.sections, vec![3, 0, 4, 5, 1, 2]);
        // Les favoris (0) descendent en dernier.
        assert!(layout.place(Piece::Section(0), Spot::Section(SECTIONS)));
        assert_eq!(layout.sections, vec![3, 4, 5, 1, 2, 0]);
    }
}
