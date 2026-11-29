pub struct Step {
    pub icon: &'static str,
    pub title: &'static str,
    pub description: &'static str,
    pub shortcuts: &'static [(&'static str, &'static str)],
}

pub const STEPS: &[Step] = &[
    Step {
        icon: "folder",
        title: "Navigate your files",
        description: "Choose a folder in the sidebar, double-click a folder to open it, or type its path. Tabs keep their own history and selection.",
        shortcuts: &[
            ("Ctrl+L", "Edit path"),
            ("Ctrl+T", "New tab"),
            ("Alt+↑", "Parent folder"),
        ],
    },
    Step {
        icon: "columns",
        title: "Choose a view",
        description: "Use Icons for a grid, List for details, Columns to explore folder levels, or Gallery for a larger preview.",
        shortcuts: &[("Ctrl+1–4", "Switch views"), ("Ctrl+5", "Split view")],
    },
    Step {
        icon: "gallery",
        title: "Quick Look",
        description: "Select a file and press Space to preview it. Use the arrow keys to move between files, then press Space or Escape to close the preview.",
        shortcuts: &[("Space", "Quick Look"), ("Alt+Enter", "Get Info")],
    },
    Step {
        icon: "search",
        title: "Search locally or in the index",
        description: "Type :f invoice to use the same Hyprdesk index as the launcher. Type :local invoice to scan the current folder and its subfolders directly.",
        shortcuts: &[
            ("Ctrl+F", "Search"),
            (":f invoice", "Hyprdesk index"),
            (":local invoice", "Direct search"),
        ],
    },
    Step {
        icon: "settings",
        title: "Manage plugins",
        description: "Use Plugins to choose a search engine and enable SMB, NFS, WebDAV or SSHFS individually. Open this tour again from the Actions menu.",
        shortcuts: &[("F1", "Guided tour"), ("Ctrl+P", "Command palette")],
    },
];
