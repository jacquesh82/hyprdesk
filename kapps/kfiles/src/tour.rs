use crate::keymap::Command;

/// Touches d'une étape : fixes, ou celles d'une commande dans le jeu choisi
/// (MLG-559).
pub enum Keys {
    Fixed(&'static str),
    Command(Command),
}

use Keys::{Command as Cmd, Fixed};

pub struct Step {
    pub icon: &'static str,
    pub title: &'static str,
    pub description: &'static str,
    pub shortcuts: &'static [(Keys, &'static str)],
}

pub const STEPS: &[Step] = &[
    Step {
        icon: "folder",
        title: "Navigate your files",
        description: "Choose a folder in the sidebar, double-click a folder to open it, or type its path. Tabs keep their own history and selection.",
        shortcuts: &[
            (Cmd(Command::EditPath), "Edit path"),
            (Cmd(Command::NewTab), "New tab"),
            (Cmd(Command::Parent), "Parent folder"),
        ],
    },
    Step {
        icon: "columns",
        title: "Choose a view",
        description: "Use Icons for a grid, List for details, Columns to explore folder levels, or Gallery for a larger preview.",
        shortcuts: &[
            (Fixed("Ctrl+1–4"), "Switch views"),
            (Cmd(Command::ZoomIn), "Zoom in"),
            (Cmd(Command::Split), "Split view"),
        ],
    },
    Step {
        icon: "gallery",
        title: "Quick Look",
        description: "Select a file and press Space to preview it. Use the arrow keys to move between files, then press Space or Escape to close the preview.",
        shortcuts: &[
            (Cmd(Command::QuickLook), "Quick Look"),
            (Cmd(Command::Properties), "Get Info"),
        ],
    },
    Step {
        icon: "search",
        title: "Search locally or in the index",
        description: "Type :f invoice to use the same Hyprdesk index as the launcher. Type :local invoice to scan the current folder and its subfolders directly.",
        shortcuts: &[
            (Cmd(Command::Search), "Search"),
            (Fixed(":f invoice"), "Hyprdesk index"),
            (Fixed(":local invoice"), "Direct search"),
        ],
    },
    Step {
        icon: "settings",
        title: "Manage plugins",
        description: "Use Plugins to choose a search engine and enable SMB, NFS, WebDAV or SSHFS individually. Open this tour again from the Actions menu.",
        shortcuts: &[
            (Cmd(Command::Tour), "Guided tour"),
            (Cmd(Command::Palette), "Command palette"),
        ],
    },
];
