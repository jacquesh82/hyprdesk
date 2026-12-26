//! HyprNote — bloc-notes de hyprdesk, texte brut et Markdown.
//!
//! Une note est un fichier ordinaire (`.md` ou `.txt`) dans un dossier
//! ordinaire : aucune base, aucun format propre. Cette bibliothèque est sans
//! iced ; la fenêtre est le binaire `hyprdesk-note` (fonction `ui`).
//!
//! - [`depot`] : liste, lecture, écriture atomique, conflits, corbeille ;
//! - [`recherche`] : sans casse ni accents, dans une note ou dans toutes ;
//! - [`annuler`] : historique d'annulation ;
//! - [`texte`] : mise en forme Markdown et compteurs ;
//! - [`syntaxe`] : coloration des formats de données (JSON, YAML, XML, INI,
//!   TOML) ;
//! - [`gros`] : gros fichiers en lecture, par morceaux (MLG-711) ;
//! - [`morceaux`] : leurs modifications, enregistrées en flux (MLG-712) ;
//! - [`colonne`] : sélection verticale (MLG-731) ;
//! - [`chemin`] : chemin JSON ou XPath sous le curseur (MLG-729) ;
//! - [`format`] : format automatique JSON et XML (MLG-730) ;
//! - [`blocs`] : blocs, sections et plan d'un Markdown (MLG-741, MLG-742).

pub mod annuler;
pub mod blocs;
pub mod chemin;
pub mod colonne;
pub mod depot;
pub mod ecart;
pub mod format;
pub mod gros;
pub mod morceaux;
pub mod recherche;
pub mod syntaxe;
pub mod texte;

pub const APP_ID: &str = "io.github.jacquesh82.HyprNote";
