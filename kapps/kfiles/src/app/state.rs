//! État de `App` rangé par domaine (MLG-570).

use crate::{
    browser::Clipboard,
    network::Mount,
    plugins::Protocol,
    udisks::{Volume, VolumeId},
};
use iced::window;
use std::{collections::HashSet, path::PathBuf};

/// Volumes montés, disques connus et opérations en cours sur eux.
#[derive(Default)]
pub struct StorageState {
    pub mounts: Vec<PathBuf>,
    pub disks: Vec<Volume>,
    pub jobs: HashSet<VolumeId>,
}

/// Sauvegardes de hyprdesk : disponibles, en cours, dossiers suivis.
#[derive(Default)]
pub struct BackupState {
    pub available: bool,
    pub busy: bool,
    pub sources: Vec<PathBuf>,
    /// La liste a été lue au moins une fois (MLG-732).
    pub listed: bool,
}

/// Montages réseau, protocoles prêts et connexion en cours.
#[derive(Default)]
pub struct NetState {
    pub mounts: Vec<Mount>,
    pub ready: Vec<Protocol>,
    pub(super) job: Option<NetworkJob>,
}

pub(super) struct NetworkJob {
    pub(super) id: u64,
    pub(super) cancel: Option<tokio::sync::oneshot::Sender<()>>,
}

#[derive(Default)]
pub struct ClipState {
    /// Copie interne de Couper/Copier : ne sert que si le presse-papiers
    /// système est injoignable (MLG-510).
    pub internal: Option<Clipboard>,
    /// Le presse-papiers système porte des fichiers ; `None` : on ne sait
    /// pas (injoignable, pas encore relevé).
    pub files: Option<bool>,
    /// Fichiers coupés en train d'être collés : à leur dépôt, le
    /// presse-papiers est vidé (ils ont changé de place).
    pub(super) pending_cut: Option<Vec<PathBuf>>,
}

#[derive(Default)]
pub(super) struct DragOut {
    /// Le bureau hyprdesk affiche l'icône d'un glissé sorti de la fenêtre
    /// (MLG-515).
    pub(super) ghost: bool,
    /// Fenêtres autour du glissé sorti de la fenêtre, relevées à sa sortie
    /// (`Some(None)` : inconnues).
    pub(super) layout: Option<Option<crate::hyprland::DragLayout>>,
    /// Glissé Wayland en cours : fenêtre, éléments et touches, pour retomber
    /// sur le pont du bureau si personne ne le prend.
    pub(super) wayland: Option<(window::Id, Vec<PathBuf>, hyprdesk_files::transfer::Keys)>,
}
