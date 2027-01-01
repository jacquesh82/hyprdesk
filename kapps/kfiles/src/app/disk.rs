//! Volumes de la barre latérale : leur menu contextuel, et le panneau des
//! partitions, commun avec HyprDisk (MLG-787).

use super::*;
use crate::browser::{DiskAction, VolumeMenu};
use hyprdesk_partitions::{
    espace::Espace,
    panneau::{self, Panneau, Suite},
};

impl App {
    pub(super) fn disk_action(
        &mut self,
        id: window::Id,
        browser: &mut Browser,
        action: DiskAction,
    ) -> Task<Message> {
        match action {
            DiskAction::Menu(target) => {
                let path = target.path.clone();
                browser.volume_menu = Some(target);
                browser.dialog = Some(Dialog::Context {
                    at: browser.pointer,
                    menu: Menu::Volume,
                });
                // Un montage réseau muet ne retient pas le menu.
                if let Some(path) = path {
                    return Task::perform(
                        {
                            let path = path.clone();
                            async move {
                                let work = tokio::task::spawn_blocking(move || Espace::de(&path));
                                tokio::time::timeout(std::time::Duration::from_secs(2), work)
                                    .await
                                    .ok()
                                    .and_then(Result::ok)
                                    .flatten()
                            }
                        },
                        move |space| Message::VolumeSpace(id, path.clone(), space),
                    );
                }
            }
            DiskAction::Panel(target, form) => {
                let (panel, task) = Panneau::ouvrir(Some(target), form);
                browser.dialog = Some(Dialog::Disk(Box::new(panel)));
                return task.map(move |m| Message::Disk(id, m));
            }
            DiskAction::Analyze(path) => {
                let started = std::process::Command::new("hyprdisk")
                    .arg("--")
                    .arg(&path)
                    .stdin(std::process::Stdio::null())
                    .spawn();
                match started {
                    // Attendu à part : pas de processus zombie.
                    Ok(mut child) => {
                        std::thread::spawn(move || child.wait());
                    }
                    Err(error) => browser.status = Some(format!("hyprdisk: {error}")),
                }
            }
        }
        Task::none()
    }

    pub(super) fn volume_space(&mut self, id: window::Id, path: &Path, space: Option<Espace>) {
        if let Some(target) = self
            .browsers
            .get_mut(&id)
            .and_then(|browser| browser.volume_menu.as_mut())
            .filter(|target| target.path.as_deref() == Some(path))
        {
            target.space = space;
        }
    }

    pub(super) fn disk_message(&mut self, id: window::Id, m: panneau::Message) -> Task<Message> {
        let Some(Browser {
            dialog: Some(Dialog::Disk(panel)),
            ..
        }) = self.browsers.get_mut(&id)
        else {
            return Task::none();
        };
        let (next, task) = panel.update(m);
        let task = task.map(move |m| Message::Disk(id, m));
        if next == Suite::Rien {
            return task;
        }
        // Démonté ou formaté : un onglet resté dessus revient à l'accueil.
        self.storage.mounts = fs::mounts();
        let home = self.with_browser(id, |app, browser| {
            if browser
                .tab()
                .place()
                .root()
                .is_some_and(|path| !path.exists())
            {
                let home = Place::Local(app.roots.home.clone());
                return app.navigate(id, browser, home, false);
            }
            Task::none()
        });
        Task::batch([task, home])
    }
}

/// Le panneau des partitions travaille : sa fenêtre attend.
pub(super) fn busy(browser: &Browser) -> bool {
    matches!(&browser.dialog, Some(Dialog::Disk(panel)) if panel.occupe())
}

impl VolumeMenu {
    /// Un volume que connaît UDisks2.
    pub fn volume(volume: &Volume) -> Self {
        Self {
            label: volume.label.clone(),
            path: volume.mount_points.first().cloned(),
            id: Some(volume.id.clone()),
            device: Some(volume.device.clone()),
            kind: volume.kind.clone(),
            size: volume.size,
            space: None,
        }
    }

    /// Un simple point de montage : le système, un partage réseau.
    pub fn mount(label: String, path: PathBuf) -> Self {
        Self {
            label,
            path: Some(path),
            id: None,
            device: None,
            kind: String::new(),
            size: 0,
            space: None,
        }
    }
}
