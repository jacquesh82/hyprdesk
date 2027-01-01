//! Entités du centre logiciel (spécification §7.1).
//!
//! Les versions sont des chaînes opaques : seul le back-end sait les
//! ordonner dans son écosystème. L'identifiant natif d'un paquet est lui
//! aussi opaque (`vlc` pour pacman, `app/org.videolan.VLC/x86_64/stable`
//! pour Flatpak) : rien hors du back-end ne le découpe.

use serde::{Deserialize, Serialize};

use crate::langue::t;

/// Famille de back-end. Seules les familles du MVP existent : une famille
/// absente d'ici n'est pas présentée comme disponible.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum BackendId {
    Pacman,
    Flatpak,
    AppImage,
    /// Back-end de démonstration : données fictives, aucune opération
    /// réelle. Réservé aux tests et à `--demo`.
    Fixture,
}

impl BackendId {
    /// Identifiant stable (base de données, journaux, `--page`).
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Pacman => "pacman",
            Self::Flatpak => "flatpak",
            Self::AppImage => "appimage",
            Self::Fixture => "fixture",
        }
    }

    /// Nom affiché. Celui de la démonstration le dit, partout.
    pub fn nom(self) -> &'static str {
        match self {
            Self::Pacman => "Pacman",
            Self::Flatpak => "Flatpak",
            Self::AppImage => "AppImage",
            Self::Fixture => t("Démonstration (fixture)"),
        }
    }

    pub fn est_demo(self) -> bool {
        self == Self::Fixture
    }

    pub fn depuis(s: &str) -> Option<Self> {
        [Self::Pacman, Self::Flatpak, Self::AppImage, Self::Fixture]
            .into_iter()
            .find(|b| b.as_str() == s)
    }
}

impl std::fmt::Display for BackendId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.nom())
    }
}

/// Périmètre d'installation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Scope {
    /// Pour toute la machine (droits d'administration).
    System,
    /// Pour l'utilisateur seul (`~/.local`, Flatpak `--user`).
    User,
}

impl Scope {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::System => "system",
            Self::User => "user",
        }
    }
}

/// Référence d'un paquet chez un back-end.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct PackageRef {
    pub backend: BackendId,
    /// Source chez le back-end (`arch:extra`, `user:flathub`…).
    pub source_id: String,
    /// Identifiant natif, opaque.
    pub native_id: String,
    pub arch: Option<String>,
    /// Branche (Flatpak `stable`, `beta`…).
    pub branch: Option<String>,
    pub scope: Scope,
}

impl PackageRef {
    /// Clé canonique : sert à l'empreinte des plans et aux tables.
    pub fn cle(&self) -> String {
        format!(
            "{}|{}|{}|{}|{}|{}",
            self.backend.as_str(),
            self.source_id,
            self.native_id,
            self.arch.as_deref().unwrap_or(""),
            self.branch.as_deref().unwrap_or(""),
            self.scope.as_str()
        )
    }
}

/// Provenance d'un rapprochement d'identités (§7.4) : aucun n'est fait sur
/// la seule ressemblance d'un nom ou d'une icône.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum LienProvenance {
    /// Identifiant AppStream déclaré par la source.
    AppStream { source_id: String },
    /// Identifiant de Desktop Entry déclaré par la source.
    DesktopId { source_id: String },
    /// Rapprochement fait à la main par l'utilisateur (réversible).
    Manuel,
}

/// Identité d'une application, indépendante des formats qui la livrent.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AppIdentity {
    /// Identifiant interne stable (l'identifiant AppStream principal s'il
    /// existe, sinon une clé dérivée du paquet).
    pub id: String,
    pub appstream_ids: Vec<String>,
    pub aliases: Vec<String>,
    /// Paquets rattachés, chacun avec la preuve du rattachement.
    pub variants: Vec<(PackageRef, LienProvenance)>,
}

/// Capture d'écran annoncée par les métadonnées.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Capture {
    pub url: String,
    pub legende: Option<String>,
}

/// Métadonnées d'affichage.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AppMetadata {
    pub name: String,
    pub summary: String,
    pub description: Option<String>,
    pub categories: Vec<String>,
    /// Nom d'icône du thème ou chemin local ; jamais une URL distante.
    pub icon: Option<String>,
    pub screenshots: Vec<Capture>,
    /// Expression SPDX telle que déclarée.
    pub license: Option<String>,
    pub homepage: Option<String>,
    /// Langue des textes (`fr`, `en`…).
    pub locale: Option<String>,
    /// D'où viennent ces métadonnées (`appstream:extra`, `pacman`…).
    pub origin: String,
}

/// Disponibilité d'un candidat.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Disponibilite {
    Disponible,
    /// Architecture ou système incompatibles.
    Incompatible,
    /// Retiré de la source ou source désactivée.
    Retire,
}

/// Paquet proposé par une source.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PackageCandidate {
    pub package: PackageRef,
    pub version: String,
    pub metadata: AppMetadata,
    pub download_size: Option<u64>,
    pub installed_size: Option<u64>,
    pub disponibilite: Disponibilite,
    pub trust: TrustAssessment,
}

/// Détails complets d'un paquet (fiche).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PackageDetails {
    pub candidate: PackageCandidate,
    pub dependencies: Vec<String>,
    /// Identifiants AppStream fournis par ce paquet (il peut en livrer
    /// plusieurs).
    pub appstream_ids: Vec<String>,
    /// Paquets avec lesquels il ne peut pas coexister.
    #[serde(default)]
    pub conflicts: Vec<String>,
    /// Fichiers livrés, quand le gestionnaire les connaît (paquet installé).
    #[serde(default)]
    pub files: Option<Vec<String>>,
}

/// État réel d'une installation, relu chez le back-end.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EtatInstallation {
    Installe,
    /// Installé comme dépendance d'un autre paquet.
    Dependance,
    /// Fichiers incomplets, paquet à réparer.
    Casse,
}

/// Paquet installé.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InstalledInstance {
    pub package: PackageRef,
    pub version: String,
    /// Installation Flatpak, profil Nix… (vide si sans objet).
    pub installation: Option<String>,
    pub etat: EtatInstallation,
    /// Desktop Entry qui lance l'application (`org.videolan.VLC.desktop`).
    pub launcher: Option<String>,
}

/// Mise à jour proposée.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UpdateCandidate {
    pub package: PackageRef,
    pub from: String,
    pub to: String,
    pub download_size: Option<u64>,
}

/// Type de source.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TypeSource {
    /// Dépôt d'un gestionnaire natif (pacman `extra`…).
    DepotNatif,
    /// Dépôt Flatpak (`flathub`).
    DepotFlatpak,
    /// Catalogue ou dossier d'AppImage.
    AppImage,
    Demonstration,
}

/// Politique de confiance d'une source.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PolitiqueConfiance {
    /// Dépôt officiel de la distribution.
    Officielle,
    /// Ajoutée et approuvée par l'administrateur ou l'utilisateur.
    Approuvee,
    /// Présente mais non approuvée : rien n'est installé sans avertissement.
    NonApprouvee,
}

/// Source de logiciels.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Source {
    pub id: String,
    pub backend: BackendId,
    pub kind: TypeSource,
    pub name: String,
    /// URI publique, sans identifiants (expurgée à la lecture).
    pub uri: Option<String>,
    pub enabled: bool,
    pub trust: PolitiqueConfiance,
    /// Dernière synchronisation de la base locale (secondes Unix), si le
    /// back-end la connaît.
    #[serde(default)]
    pub synchronise: Option<u64>,
}

/// Retire `utilisateur:motdepasse@` d'une URI avant de l'afficher ou de la
/// garder.
pub fn expurger_uri(uri: &str) -> String {
    let Some((schema, reste)) = uri.split_once("://") else {
        return uri.to_string();
    };
    let fin_hote = reste.find('/').unwrap_or(reste.len());
    match reste[..fin_hote].rfind('@') {
        Some(at) => format!("{schema}://{}", &reste[at + 1..]),
        None => uri.to_string(),
    }
}

/// Preuve d'intégrité disponible.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Integrite {
    /// Signature vérifiée par le gestionnaire (pacman, OSTree).
    SignatureVerifiee,
    /// Somme de contrôle publiée par une source de confiance.
    SommeControle,
    Aucune,
    Inconnue,
}

/// Confinement à l'exécution.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Confinement {
    /// Paquet natif : mêmes droits que l'utilisateur.
    Aucun,
    /// Bac à sable Flatpak, avec ses permissions.
    BacASable,
    Inconnu,
}

/// Évaluation de confiance d'un candidat : ce qui est su, et ce qui ne l'est
/// pas (les inconnues sont affichées, jamais tues).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TrustAssessment {
    pub origin: String,
    pub integrite: Integrite,
    pub source_trust: PolitiqueConfiance,
    pub confinement: Confinement,
    pub inconnues: Vec<String>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn identifiants_stables() {
        for b in [
            BackendId::Pacman,
            BackendId::Flatpak,
            BackendId::AppImage,
            BackendId::Fixture,
        ] {
            assert_eq!(BackendId::depuis(b.as_str()), Some(b));
            let json = serde_json::to_string(&b).unwrap();
            assert_eq!(json, format!("\"{}\"", b.as_str()));
        }
        assert!(BackendId::Fixture.est_demo());
        assert!(!BackendId::Pacman.est_demo());
    }

    #[test]
    fn uri_expurgee() {
        assert_eq!(
            expurger_uri("https://moi:secret@depot.example/arch/$repo"),
            "https://depot.example/arch/$repo"
        );
        assert_eq!(
            expurger_uri("https://depot.example/a@b"),
            "https://depot.example/a@b"
        );
        assert_eq!(expurger_uri("file:///srv/depot"), "file:///srv/depot");
        assert_eq!(expurger_uri("sans-schema"), "sans-schema");
    }

    #[test]
    fn cle_distingue_le_perimetre() {
        let mut a = PackageRef {
            backend: BackendId::Flatpak,
            source_id: "flathub".into(),
            native_id: "app/org.videolan.VLC/x86_64/stable".into(),
            arch: Some("x86_64".into()),
            branch: Some("stable".into()),
            scope: Scope::User,
        };
        let u = a.cle();
        a.scope = Scope::System;
        assert_ne!(u, a.cle());
    }
}
