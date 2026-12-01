//! Le compte Mindlog.ID de la session (MLG-487), pour Réglages → Comptes
//! Internet.
//!
//! Un service du cœur : hyprdesk est un client OAuth 2.1 / OpenID Connect
//! natif de `mindlog.idp` (<https://idp.mindlog.today>), comme le décrit le
//! guide de l'intégrateur de l'IdP :
//! - **découverte** : `/.well-known/openid-configuration`, dont on prend
//!   toutes les adresses (jamais recomposées), émetteur vérifié ;
//! - **client public** par enregistrement dynamique (RFC 7591), une fois par
//!   poste : dix adresses de retour fixes sur la boucle locale
//!   (`http://127.0.0.1:<port>/callback`, [`PORTS`]), l'IdP comparant
//!   l'adresse à l'égalité exacte. Un client enregistré mais jamais servi
//!   est purgé par l'IdP au bout de sept jours : tant qu'aucune connexion
//!   n'a abouti, il est réenregistré à chaque essai ;
//! - **code d'autorisation avec PKCE S256** (RFC 7636, RFC 8252) : la page de
//!   consentement s'ouvre dans le navigateur, où la session mindlog est
//!   peut-être déjà ouverte (un clic, aucun mot de passe tapé ici) ; le
//!   retour arrive sur un port de la boucle locale, `state` vérifié ;
//! - **jetons** : le jeton de rafraîchissement (60 jours, tourné à chaque
//!   usage, brûlé dès qu'il est présenté) dans le Secret Service
//!   (`secret-tool`, donc le trousseau myMFA ou gnome-keyring), écrit
//!   **avant** de rendre le nouveau jeton d'accès ; le jeton d'accès (une
//!   heure) en mémoire seulement ; un seul rafraîchissement à la fois ;
//! - **identité** par `userinfo` (`sub`, handle, email et sa vérification) ;
//! - **déconnexion** : révocation du jeton de rafraîchissement (RFC 7009),
//!   puis oubli local. La session du navigateur et le consentement se
//!   gèrent sur l'écran de compte de l'IdP.
//!
//! Les appels HTTP passent par curl, configuration (adresse, corps, jetons)
//! sur l'entrée standard : rien sur la ligne de commande.

use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

/// L'émetteur de Mindlog.ID.
pub const ÉMETTEUR: &str = "https://idp.mindlog.today";
/// L'écran de compte de l'IdP (sessions, applications connectées).
pub const PAGE_COMPTE: &str = "https://idp.mindlog.today/";
/// Les ports de retour sur la boucle locale, enregistrés tous les dix
/// (plafond de l'IdP) : le premier libre sert.
pub const PORTS: [u16; 10] = [
    47_231, 47_232, 47_233, 47_234, 47_235, 47_236, 47_237, 47_238, 47_239, 47_240,
];
/// Le chemin de retour.
const RETOUR: &str = "/callback";
/// Ce que hyprdesk demande : l'identité OpenID et le profil (accordé
/// d'office). Demander plus ramènerait l'écran de consentement à chaque
/// nouvelle catégorie : chaque module qui en aura besoin l'ajoutera.
pub const SCOPE: &str = "openid mindlog:profile";
/// Le nom du client montré sur l'écran de consentement.
const NOM_CLIENT: &str = "hyprdesk";
/// Le service du trousseau.
const TROUSSEAU: &str = "hyprdesk-mindlog-id";
/// L'attente de la connexion dans le navigateur.
pub const ATTENTE: Duration = Duration::from_secs(10 * 60);
/// Marge avant l'expiration d'un jeton d'accès : rafraîchi avant.
const MARGE: Duration = Duration::from_secs(60);

/// Les adresses publiées par l'IdP.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Métadonnées {
    pub issuer: String,
    pub authorization_endpoint: String,
    pub token_endpoint: String,
    pub registration_endpoint: String,
    pub revocation_endpoint: String,
    pub userinfo_endpoint: String,
}

/// Ce que le poste garde du compte (`$XDG_STATE_HOME/hyprdesk/mindlog-id.json`) :
/// rien de secret.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Compte {
    pub émetteur: String,
    /// Le client enregistré (`mc_…`).
    pub client_id: String,
    /// Une connexion a abouti avec ce client : l'IdP ne le purgera pas.
    pub client_servi: bool,
    /// L'identité, vide tant qu'on n'est pas connecté.
    #[serde(default)]
    pub sub: String,
    /// Le handle mindlog (`name` de userinfo).
    #[serde(default)]
    pub handle: String,
    #[serde(default)]
    pub email: Option<String>,
    #[serde(default)]
    pub email_vérifié: bool,
    /// Le scope accordé (celui de la réponse, pas celui demandé).
    #[serde(default)]
    pub scope: String,
    /// Connexion faite le (secondes depuis 1970).
    #[serde(default)]
    pub connecté_le: i64,
}

impl Compte {
    pub fn connecté(&self) -> bool {
        !self.sub.is_empty()
    }

    /// Le scope accordé contient-il `s` ?
    pub fn a_le_scope(&self, s: &str) -> bool {
        self.scope.split_whitespace().any(|x| x == s)
    }
}

/// L'état montré par le volet.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum Etat {
    #[default]
    Inconnu,
    /// Pas de compte sur ce poste.
    Déconnecté,
    /// Connecté, jeton de rafraîchissement au trousseau.
    Connecté(Compte),
    /// Le compte est connu mais son jeton manque ou a été refusé : se
    /// reconnecter.
    ÀReconnecter(Compte),
}

// ─── Petits outils ───────────────────────────────────────────────────────

/// SHA-256 (FIPS 180-4), pour le défi PKCE.
pub fn sha256(données: &[u8]) -> [u8; 32] {
    const K: [u32; 64] = [
        0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4,
        0xab1c5ed5, 0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe,
        0x9bdc06a7, 0xc19bf174, 0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f,
        0x4a7484aa, 0x5cb0a9dc, 0x76f988da, 0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7,
        0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967, 0x27b70a85, 0x2e1b2138, 0x4d2c6dfc,
        0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85, 0xa2bfe8a1, 0xa81a664b,
        0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070, 0x19a4c116,
        0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
        0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7,
        0xc67178f2,
    ];
    let mut h: [u32; 8] = [
        0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab,
        0x5be0cd19,
    ];
    let mut m = données.to_vec();
    let bits = (données.len() as u64).wrapping_mul(8);
    m.push(0x80);
    while m.len() % 64 != 56 {
        m.push(0);
    }
    m.extend_from_slice(&bits.to_be_bytes());
    for bloc in m.chunks(64) {
        let mut w = [0u32; 64];
        for (i, mot) in bloc.chunks(4).enumerate() {
            w[i] = u32::from_be_bytes([mot[0], mot[1], mot[2], mot[3]]);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16]
                .wrapping_add(s0)
                .wrapping_add(w[i - 7])
                .wrapping_add(s1);
        }
        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut hh] = h;
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ (!e & g);
            let t1 = hh
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(K[i])
                .wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let t2 = s0.wrapping_add(maj);
            hh = g;
            g = f;
            f = e;
            e = d.wrapping_add(t1);
            d = c;
            c = b;
            b = a;
            a = t1.wrapping_add(t2);
        }
        for (x, v) in h.iter_mut().zip([a, b, c, d, e, f, g, hh]) {
            *x = x.wrapping_add(v);
        }
    }
    let mut out = [0u8; 32];
    for (i, v) in h.iter().enumerate() {
        out[i * 4..i * 4 + 4].copy_from_slice(&v.to_be_bytes());
    }
    out
}

fn b64url(o: &[u8]) -> String {
    use base64::Engine;
    base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(o)
}

/// Un aléa base64url de `n` octets (CSPRNG de `rand`).
fn aléa(n: usize) -> String {
    let v: Vec<u8> = (0..n).map(|_| rand::random::<u8>()).collect();
    b64url(&v)
}

/// Le défi PKCE S256 d'un vérificateur.
pub fn défi(vérificateur: &str) -> String {
    b64url(&sha256(vérificateur.as_bytes()))
}

/// Encodage d'une valeur de requête (RFC 3986 : seuls les non réservés
/// passent).
pub fn enc(s: &str) -> String {
    use percent_encoding::{AsciiSet, NON_ALPHANUMERIC, utf8_percent_encode};
    const SET: &AsciiSet = &NON_ALPHANUMERIC
        .remove(b'-')
        .remove(b'.')
        .remove(b'_')
        .remove(b'~');
    utf8_percent_encode(s, SET).to_string()
}

fn déc(s: &str) -> String {
    percent_encoding::percent_decode_str(&s.replace('+', " "))
        .decode_utf8_lossy()
        .into_owned()
}

/// Un corps `application/x-www-form-urlencoded`.
pub fn formulaire(champs: &[(&str, &str)]) -> String {
    champs
        .iter()
        .map(|(k, v)| format!("{}={}", enc(k), enc(v)))
        .collect::<Vec<_>>()
        .join("&")
}

/// L'adresse de retour d'un port.
pub fn retour(port: u16) -> String {
    format!("http://127.0.0.1:{port}{RETOUR}")
}

/// L'adresse de la demande d'autorisation.
pub fn adresse_autorisation(
    m: &Métadonnées,
    client_id: &str,
    port: u16,
    défi: &str,
    state: &str,
    nonce: &str,
) -> String {
    let q = formulaire(&[
        ("response_type", "code"),
        ("client_id", client_id),
        ("redirect_uri", &retour(port)),
        ("code_challenge", défi),
        ("code_challenge_method", "S256"),
        ("scope", SCOPE),
        ("state", state),
        ("nonce", nonce),
    ]);
    let sep = if m.authorization_endpoint.contains('?') {
        '&'
    } else {
        '?'
    };
    format!("{}{sep}{q}", m.authorization_endpoint)
}

/// Ce que rapporte le retour du navigateur.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Retour {
    Code(String),
    Erreur(String),
    /// Pas pour nous (autre chemin, `state` étranger) : on attend encore.
    Autre,
}

/// Lit la ligne de requête du retour (`GET /callback?code=…&state=… HTTP/1.1`).
pub fn lire_retour(ligne: &str, state: &str) -> Retour {
    let mut m = ligne.split_whitespace();
    let (Some("GET"), Some(cible)) = (m.next(), m.next()) else {
        return Retour::Autre;
    };
    let (chemin, requête) = cible.split_once('?').unwrap_or((cible, ""));
    if chemin != RETOUR {
        return Retour::Autre;
    }
    let mut code = None;
    let mut erreur = None;
    let mut st = None;
    for paire in requête.split('&') {
        let (k, v) = paire.split_once('=').unwrap_or((paire, ""));
        match k {
            "code" => code = Some(déc(v)),
            "error" => erreur = Some(déc(v)),
            "state" => st = Some(déc(v)),
            _ => {}
        }
    }
    if st.as_deref() != Some(state) {
        return Retour::Autre;
    }
    match (code, erreur) {
        (_, Some(e)) => Retour::Erreur(e),
        (Some(c), None) if !c.is_empty() => Retour::Code(c),
        _ => Retour::Autre,
    }
}

// ─── HTTP par curl ───────────────────────────────────────────────────────

fn curl_quote(s: &str) -> String {
    let mut o = String::from("\"");
    for c in s.chars() {
        match c {
            '"' | '\\' => {
                o.push('\\');
                o.push(c);
            }
            '\n' | '\r' => {}
            c => o.push(c),
        }
    }
    o.push('"');
    o
}

/// Le corps d'une requête.
enum Corps<'a> {
    Aucun,
    Formulaire(&'a str),
    Json(&'a str),
}

/// Une requête par curl, tout sur l'entrée standard ; rend (code, corps).
fn http(url: &str, corps: Corps<'_>, porteur: Option<&str>) -> Result<(u16, String), String> {
    if !url.starts_with("https://") {
        return Err(crate::tr!(
            "adresse non chiffrée refusée : {u}",
            u = url.to_string()
        ));
    }
    let mut conf = format!("url = {}\n", curl_quote(url));
    conf.push_str("user-agent = \"hyprdesk\"\n");
    match corps {
        Corps::Aucun => {}
        Corps::Formulaire(f) => {
            conf.push_str("header = \"content-type: application/x-www-form-urlencoded\"\n");
            conf.push_str(&format!("data = {}\n", curl_quote(f)));
        }
        Corps::Json(j) => {
            conf.push_str("header = \"content-type: application/json\"\n");
            conf.push_str(&format!("data = {}\n", curl_quote(j)));
        }
    }
    if let Some(t) = porteur {
        conf.push_str(&format!(
            "header = {}\n",
            curl_quote(&format!("authorization: Bearer {t}"))
        ));
    }
    let mut child = Command::new("curl")
        .args([
            "-sS",
            "--proto",
            "=https",
            "--max-time",
            "20",
            "-w",
            "\n%{http_code}",
            "-K",
            "-",
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| crate::tr!("curl : {e}", e = e.to_string()))?;
    if let Some(mut i) = child.stdin.take() {
        let _ = i.write_all(conf.as_bytes());
    }
    let o = child.wait_with_output().map_err(|e| e.to_string())?;
    if !o.status.success() {
        return Err(crate::tr!(
            "curl : {e}",
            e = String::from_utf8_lossy(&o.stderr).trim().to_string()
        ));
    }
    let out = String::from_utf8_lossy(&o.stdout).into_owned();
    let (corps, code) = out.rsplit_once('\n').unwrap_or((out.as_str(), ""));
    Ok((code.trim().parse().unwrap_or(0), corps.to_string()))
}

/// Une requête hors du fil asynchrone.
async fn http_async(
    url: String,
    corps: Option<(bool, String)>,
    porteur: Option<String>,
) -> Result<(u16, String), String> {
    tokio::task::spawn_blocking(move || {
        let c = match &corps {
            None => Corps::Aucun,
            Some((true, j)) => Corps::Json(j),
            Some((false, f)) => Corps::Formulaire(f),
        };
        http(&url, c, porteur.as_deref())
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Le motif d'une erreur OAuth (`error_description`, sinon `error`).
pub fn motif(code: u16, corps: &str) -> String {
    let v: serde_json::Value = serde_json::from_str(corps).unwrap_or_default();
    let d = v["error_description"]
        .as_str()
        .or(v["error"].as_str())
        .map(str::to_string)
        .unwrap_or_else(|| corps.chars().take(160).collect());
    if code == 429 {
        crate::i18n::tr("trop de tentatives : réessayez dans quelques minutes").to_string()
    } else {
        crate::tr!("HTTP {c} : {d}", c = code.to_string(), d = d)
    }
}

// ─── Découverte, enregistrement ──────────────────────────────────────────

pub async fn découvrir() -> Result<Métadonnées, String> {
    let (code, corps) = http_async(
        format!("{ÉMETTEUR}/.well-known/openid-configuration"),
        None,
        None,
    )
    .await?;
    if code != 200 {
        return Err(motif(code, &corps));
    }
    let m: Métadonnées = serde_json::from_str(&corps)
        .map_err(|_| crate::i18n::tr("métadonnées de l'IdP illisibles").to_string())?;
    vérifier_métadonnées(&m)?;
    Ok(m)
}

/// L'émetteur est le bon, et toutes les adresses sont chez lui en https.
pub fn vérifier_métadonnées(m: &Métadonnées) -> Result<(), String> {
    if m.issuer.trim_end_matches('/') != ÉMETTEUR {
        return Err(crate::tr!("émetteur inattendu : {i}", i = m.issuer.clone()));
    }
    for u in [
        &m.authorization_endpoint,
        &m.token_endpoint,
        &m.registration_endpoint,
        &m.revocation_endpoint,
        &m.userinfo_endpoint,
    ] {
        if !u.starts_with(&format!("{ÉMETTEUR}/")) {
            return Err(crate::tr!("adresse hors de l'IdP : {u}", u = u.clone()));
        }
    }
    Ok(())
}

/// Le corps d'enregistrement du client : les dix retours de la boucle
/// locale.
pub fn corps_enregistrement() -> String {
    serde_json::json!({
        "redirect_uris": PORTS.iter().map(|p| retour(*p)).collect::<Vec<_>>(),
        "client_name": NOM_CLIENT,
        "token_endpoint_auth_method": "none",
    })
    .to_string()
}

async fn enregistrer(m: &Métadonnées) -> Result<String, String> {
    let (code, corps) = http_async(
        m.registration_endpoint.clone(),
        Some((true, corps_enregistrement())),
        None,
    )
    .await?;
    if !(200..300).contains(&code) {
        return Err(motif(code, &corps));
    }
    let v: serde_json::Value = serde_json::from_str(&corps).unwrap_or_default();
    v["client_id"]
        .as_str()
        .filter(|c| !c.is_empty())
        .map(str::to_string)
        .ok_or_else(|| crate::i18n::tr("enregistrement du client illisible").to_string())
}

// ─── Fichier d'état, trousseau ───────────────────────────────────────────

pub fn chemin_état() -> PathBuf {
    std::env::var_os("XDG_STATE_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(".local/state")
        })
        .join("hyprdesk")
        .join("mindlog-id.json")
}

pub fn lire_compte() -> Option<Compte> {
    let t = std::fs::read_to_string(chemin_état()).ok()?;
    serde_json::from_str(&t).ok()
}

fn écrire_compte(c: &Compte) -> Result<(), String> {
    use std::os::unix::fs::OpenOptionsExt;
    let p = chemin_état();
    if let Some(d) = p.parent() {
        std::fs::create_dir_all(d).map_err(|e| e.to_string())?;
    }
    let tmp = p.with_extension("json.tmp");
    let mut f = std::fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .mode(0o600)
        .open(&tmp)
        .map_err(|e| e.to_string())?;
    f.write_all(
        serde_json::to_string_pretty(c)
            .unwrap_or_default()
            .as_bytes(),
    )
    .map_err(|e| e.to_string())?;
    std::fs::rename(&tmp, &p).map_err(|e| e.to_string())
}

fn attributs(sub: &str) -> [&str; 4] {
    ["service", TROUSSEAU, "sub", sub]
}

/// Le jeton de rafraîchissement au trousseau.
fn lire_rafraîchissement(sub: &str) -> Option<String> {
    let o = Command::new("secret-tool")
        .arg("lookup")
        .args(attributs(sub))
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .ok()?;
    let t = String::from_utf8(o.stdout).ok()?.trim().to_string();
    (o.status.success() && !t.is_empty()).then_some(t)
}

fn écrire_rafraîchissement(sub: &str, jeton: &str) -> Result<(), String> {
    let mut child = Command::new("secret-tool")
        .arg("store")
        .arg("--label=Mindlog.ID (hyprdesk)")
        .args(attributs(sub))
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| {
            crate::tr!(
                "secret-tool introuvable (paquet libsecret) : {e}",
                e = e.to_string()
            )
        })?;
    if let Some(mut i) = child.stdin.take() {
        i.write_all(jeton.as_bytes()).map_err(|e| e.to_string())?;
    }
    let o = child.wait_with_output().map_err(|e| e.to_string())?;
    if o.status.success() {
        Ok(())
    } else {
        Err(crate::tr!(
            "trousseau : {e}",
            e = String::from_utf8_lossy(&o.stderr).trim().to_string()
        ))
    }
}

fn effacer_rafraîchissement(sub: &str) {
    let _ = Command::new("secret-tool")
        .arg("clear")
        .args(attributs(sub))
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
}

// ─── Jetons ──────────────────────────────────────────────────────────────

/// Le jeton d'accès en mémoire, et son échéance.
static ACCÈS: std::sync::Mutex<Option<(String, Instant)>> = std::sync::Mutex::new(None);
/// Un seul rafraîchissement à la fois : le jeton présenté est brûlé.
static ROTATION: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// Une réponse du point de jetons.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Jetons {
    pub accès: String,
    pub rafraîchissement: Option<String>,
    pub durée: u64,
    pub scope: String,
}

pub fn jetons_de(corps: &str) -> Option<Jetons> {
    let v: serde_json::Value = serde_json::from_str(corps).ok()?;
    Some(Jetons {
        accès: v["access_token"].as_str()?.to_string(),
        rafraîchissement: v["refresh_token"].as_str().map(str::to_string),
        durée: v["expires_in"].as_u64().unwrap_or(3600),
        scope: v["scope"].as_str().unwrap_or("").to_string(),
    })
}

fn garder_accès(j: &Jetons) {
    let fin = Instant::now() + Duration::from_secs(j.durée).saturating_sub(MARGE);
    if let Ok(mut a) = ACCÈS.lock() {
        *a = Some((j.accès.clone(), fin));
    }
}

fn oublier_accès() {
    if let Ok(mut a) = ACCÈS.lock() {
        *a = None;
    }
}

/// L'identité lue par userinfo.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Identité {
    pub sub: String,
    pub handle: String,
    pub email: Option<String>,
    pub email_vérifié: bool,
}

pub fn identité_de(corps: &str) -> Option<Identité> {
    let v: serde_json::Value = serde_json::from_str(corps).ok()?;
    let sub = match &v["sub"] {
        serde_json::Value::String(s) => s.clone(),
        serde_json::Value::Number(n) => n.to_string(),
        _ => return None,
    };
    Some(Identité {
        sub,
        handle: v["name"].as_str().unwrap_or("").to_string(),
        email: v["email"].as_str().map(str::to_string),
        email_vérifié: v["email_verified"].as_bool().unwrap_or(false),
    })
}

async fn userinfo(m: &Métadonnées, accès: &str) -> Result<Identité, String> {
    let (code, corps) =
        http_async(m.userinfo_endpoint.clone(), None, Some(accès.to_string())).await?;
    if code != 200 {
        return Err(motif(code, &corps));
    }
    identité_de(&corps).ok_or_else(|| crate::i18n::tr("identité illisible").to_string())
}

/// Un jeton d'accès valable pour le compte de la session : celui en
/// mémoire, sinon un rafraîchissement (le nouveau jeton de
/// rafraîchissement est rangé avant d'être rendu). `Err` : pas connecté,
/// ou session perdue (il faut se reconnecter).
pub async fn jeton() -> Result<String, String> {
    if let Ok(a) = ACCÈS.lock()
        && let Some((t, fin)) = a.as_ref()
        && Instant::now() < *fin
    {
        return Ok(t.clone());
    }
    let _verrou = ROTATION.lock().await;
    // Un autre appel a pu rafraîchir pendant l'attente.
    if let Ok(a) = ACCÈS.lock()
        && let Some((t, fin)) = a.as_ref()
        && Instant::now() < *fin
    {
        return Ok(t.clone());
    }
    let compte = tokio::task::spawn_blocking(lire_compte)
        .await
        .ok()
        .flatten()
        .filter(Compte::connecté)
        .ok_or_else(|| crate::i18n::tr("aucun compte Mindlog.ID sur ce poste").to_string())?;
    let sub = compte.sub.clone();
    let r = tokio::task::spawn_blocking(move || lire_rafraîchissement(&sub))
        .await
        .ok()
        .flatten()
        .ok_or_else(|| {
            crate::i18n::tr("jeton absent du trousseau : reconnectez-vous").to_string()
        })?;
    let m = découvrir().await?;
    let (code, corps) = http_async(
        m.token_endpoint.clone(),
        Some((
            false,
            formulaire(&[
                ("grant_type", "refresh_token"),
                ("client_id", &compte.client_id),
                ("refresh_token", &r),
            ]),
        )),
        None,
    )
    .await?;
    if code != 200 {
        if code == 400 {
            // Jeton brûlé ou périmé : la session est perdue.
            let sub = compte.sub.clone();
            let _ = tokio::task::spawn_blocking(move || effacer_rafraîchissement(&sub)).await;
        }
        return Err(motif(code, &corps));
    }
    let j = jetons_de(&corps).ok_or_else(|| crate::i18n::tr("réponse illisible").to_string())?;
    if let Some(nouveau) = j.rafraîchissement.clone() {
        let sub = compte.sub.clone();
        tokio::task::spawn_blocking(move || écrire_rafraîchissement(&sub, &nouveau))
            .await
            .map_err(|e| e.to_string())??;
    }
    garder_accès(&j);
    Ok(j.accès)
}

// ─── Gestes ──────────────────────────────────────────────────────────────

/// L'état du compte sur ce poste.
pub async fn état() -> Etat {
    let Some(c) = tokio::task::spawn_blocking(lire_compte)
        .await
        .ok()
        .flatten()
    else {
        return Etat::Déconnecté;
    };
    if !c.connecté() {
        return Etat::Déconnecté;
    }
    let sub = c.sub.clone();
    let a = tokio::task::spawn_blocking(move || lire_rafraîchissement(&sub).is_some())
        .await
        .unwrap_or(false);
    if a {
        Etat::Connecté(c)
    } else {
        Etat::ÀReconnecter(c)
    }
}

/// Le port libre de la boucle locale, et son écoute.
async fn écouter() -> Result<(tokio::net::TcpListener, u16), String> {
    for p in PORTS {
        if let Ok(l) = tokio::net::TcpListener::bind(("127.0.0.1", p)).await {
            return Ok((l, p));
        }
    }
    Err(crate::i18n::tr("aucun port de retour libre (47231 à 47240)").to_string())
}

/// La page rendue au navigateur au retour.
fn page(ok: bool) -> String {
    let (titre, texte) = if ok {
        (
            crate::i18n::tr("Connecté à Mindlog.ID"),
            crate::i18n::tr("hyprdesk a reçu l'autorisation. Vous pouvez fermer cet onglet."),
        )
    } else {
        (
            crate::i18n::tr("Connexion refusée"),
            crate::i18n::tr("hyprdesk n'a pas reçu l'autorisation. Vous pouvez fermer cet onglet."),
        )
    };
    let corps = format!(
        "<!doctype html><html><head><meta charset=\"utf-8\"><title>{titre}</title></head>\
         <body style=\"font-family:sans-serif;max-width:32em;margin:4em auto\">\
         <h1>{titre}</h1><p>{texte}</p></body></html>"
    );
    format!(
        "HTTP/1.1 200 OK\r\ncontent-type: text/html; charset=utf-8\r\ncontent-length: {}\r\ncache-control: no-store\r\nconnection: close\r\n\r\n{corps}",
        corps.len()
    )
}

/// Attend le retour du navigateur sur l'écoute ; `arrêt` levé, l'attente
/// cesse.
pub async fn attendre_retour(
    l: tokio::net::TcpListener,
    state: &str,
    arrêt: &AtomicBool,
    délai: Duration,
) -> Result<String, String> {
    let fin = Instant::now() + délai;
    loop {
        if arrêt.load(Ordering::Relaxed) {
            return Err(crate::i18n::tr("connexion annulée").to_string());
        }
        if Instant::now() >= fin {
            return Err(
                crate::i18n::tr("connexion non faite dans le navigateur à temps").to_string(),
            );
        }
        let Ok(Ok((mut s, _))) = tokio::time::timeout(Duration::from_secs(1), l.accept()).await
        else {
            continue;
        };
        let mut buf = vec![0u8; 8192];
        let n = tokio::time::timeout(Duration::from_secs(5), s.read(&mut buf))
            .await
            .ok()
            .and_then(Result::ok)
            .unwrap_or(0);
        let texte = String::from_utf8_lossy(&buf[..n]);
        let ligne = texte.lines().next().unwrap_or("");
        match lire_retour(ligne, state) {
            Retour::Code(c) => {
                let _ = s.write_all(page(true).as_bytes()).await;
                return Ok(c);
            }
            Retour::Erreur(e) => {
                let _ = s.write_all(page(false).as_bytes()).await;
                return Err(if e == "access_denied" {
                    crate::i18n::tr("autorisation refusée dans le navigateur").to_string()
                } else {
                    crate::tr!("refus de l'IdP : {e}", e = e)
                });
            }
            Retour::Autre => {
                let _ = s
                    .write_all(
                        b"HTTP/1.1 404 Not Found\r\ncontent-length: 0\r\nconnection: close\r\n\r\n",
                    )
                    .await;
            }
        }
    }
}

/// Se connecter : enregistrement du client s'il le faut, page de
/// consentement dans le navigateur, retour sur la boucle locale, échange du
/// code, identité. `ouvrir` reçoit l'adresse à ouvrir dans le navigateur.
pub async fn connecter(
    arrêt: Arc<AtomicBool>,
    ouvrir: impl FnOnce(&str) + Send,
) -> Result<Compte, String> {
    let m = découvrir().await?;
    let (l, port) = écouter().await?;
    let ancien = tokio::task::spawn_blocking(lire_compte)
        .await
        .ok()
        .flatten()
        .filter(|c| c.émetteur == m.issuer && !c.client_id.is_empty());
    // Client jamais servi : peut-être purgé (sept jours) ; réenregistré.
    let client_id = match &ancien {
        Some(c) if c.client_servi => c.client_id.clone(),
        _ => {
            let id = enregistrer(&m).await?;
            let c = Compte {
                émetteur: m.issuer.clone(),
                client_id: id.clone(),
                ..Default::default()
            };
            tokio::task::spawn_blocking(move || écrire_compte(&c))
                .await
                .map_err(|e| e.to_string())??;
            id
        }
    };
    let vérificateur = aléa(32);
    let state = aléa(16);
    let nonce = aléa(16);
    let url = adresse_autorisation(&m, &client_id, port, &défi(&vérificateur), &state, &nonce);
    ouvrir(&url);
    let code = attendre_retour(l, &state, &arrêt, ATTENTE).await?;
    // Le code vit cinq minutes et ne s'échange qu'une fois.
    let (c, corps) = http_async(
        m.token_endpoint.clone(),
        Some((
            false,
            formulaire(&[
                ("grant_type", "authorization_code"),
                ("code", &code),
                ("redirect_uri", &retour(port)),
                ("client_id", &client_id),
                ("code_verifier", &vérificateur),
            ]),
        )),
        None,
    )
    .await?;
    if c != 200 {
        return Err(motif(c, &corps));
    }
    let j = jetons_de(&corps).ok_or_else(|| crate::i18n::tr("réponse illisible").to_string())?;
    let id = userinfo(&m, &j.accès).await?;
    let r = j.rafraîchissement.clone().ok_or_else(|| {
        crate::i18n::tr("l'IdP n'a pas rendu de jeton de rafraîchissement").to_string()
    })?;
    {
        let sub = id.sub.clone();
        tokio::task::spawn_blocking(move || écrire_rafraîchissement(&sub, &r))
            .await
            .map_err(|e| e.to_string())??;
    }
    garder_accès(&j);
    let compte = Compte {
        émetteur: m.issuer.clone(),
        client_id,
        client_servi: true,
        sub: id.sub,
        handle: id.handle,
        email: id.email,
        email_vérifié: id.email_vérifié,
        scope: j.scope,
        connecté_le: chrono::Utc::now().timestamp(),
    };
    let c2 = compte.clone();
    tokio::task::spawn_blocking(move || écrire_compte(&c2))
        .await
        .map_err(|e| e.to_string())??;
    Ok(compte)
}

/// Vérifie la connexion (jeton valable, identité relue) et met à jour le
/// handle et l'email.
pub async fn vérifier() -> Result<Compte, String> {
    let t = jeton().await?;
    let m = découvrir().await?;
    let id = userinfo(&m, &t).await?;
    let mut c = tokio::task::spawn_blocking(lire_compte)
        .await
        .ok()
        .flatten()
        .ok_or_else(|| crate::i18n::tr("aucun compte Mindlog.ID sur ce poste").to_string())?;
    c.handle = id.handle;
    c.email = id.email;
    c.email_vérifié = id.email_vérifié;
    let c2 = c.clone();
    tokio::task::spawn_blocking(move || écrire_compte(&c2))
        .await
        .map_err(|e| e.to_string())??;
    Ok(c)
}

/// Se déconnecter : le jeton de rafraîchissement révoqué chez l'IdP, puis
/// oublié ici. Le client reste enregistré (une reconnexion ne
/// redemande pas d'enregistrement).
pub async fn déconnecter() -> Result<(), String> {
    let Some(mut c) = tokio::task::spawn_blocking(lire_compte)
        .await
        .ok()
        .flatten()
    else {
        return Ok(());
    };
    let _verrou = ROTATION.lock().await;
    let sub = c.sub.clone();
    let r = tokio::task::spawn_blocking(move || lire_rafraîchissement(&sub))
        .await
        .ok()
        .flatten();
    let accès = ACCÈS
        .lock()
        .ok()
        .and_then(|a| a.as_ref().map(|(t, _)| t.clone()));
    oublier_accès();
    let mut révoqué = Ok(());
    if r.is_some() || accès.is_some() {
        match découvrir().await {
            Ok(m) => {
                for t in r.iter().chain(accès.iter()) {
                    if let Err(e) = http_async(
                        m.revocation_endpoint.clone(),
                        Some((false, formulaire(&[("token", t)]))),
                        None,
                    )
                    .await
                    {
                        révoqué = Err(e);
                    }
                }
            }
            Err(e) => révoqué = Err(e),
        }
    }
    let sub = c.sub.clone();
    let _ = tokio::task::spawn_blocking(move || effacer_rafraîchissement(&sub)).await;
    c.sub.clear();
    c.handle.clear();
    c.email = None;
    c.email_vérifié = false;
    c.scope.clear();
    c.connecté_le = 0;
    tokio::task::spawn_blocking(move || écrire_compte(&c))
        .await
        .map_err(|e| e.to_string())??;
    // Oublié ici dans tous les cas ; l'échec de la révocation est dit.
    révoqué.map_err(|e| {
        crate::tr!(
            "déconnecté ici, mais la révocation chez l'IdP a échoué : {e}",
            e = e
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hex(o: &[u8]) -> String {
        o.iter().map(|b| format!("{b:02x}")).collect()
    }

    #[test]
    fn sha256_vecteurs() {
        assert_eq!(
            hex(&sha256(b"")),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
        assert_eq!(
            hex(&sha256(b"abc")),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        assert_eq!(
            hex(&sha256(
                b"abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq"
            )),
            "248d6a61d20638b8e5c026930c3e6039a33ce45964ff2167f6ecedd419db06c1"
        );
        // Un million de « a » : plusieurs blocs.
        assert_eq!(
            hex(&sha256(&vec![b'a'; 1_000_000])),
            "cdc76e5c9914fb9281a1c7e284d73e67f1809a48a497200e046d39ccc7112cd0"
        );
    }

    #[test]
    fn pkce_de_la_rfc_7636() {
        // RFC 7636, annexe B.
        assert_eq!(
            défi("dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk"),
            "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM"
        );
        let v = aléa(32);
        assert_eq!(v.len(), 43, "43 caractères : le minimum de l'IdP");
        assert_ne!(v, aléa(32));
    }

    fn méta() -> Métadonnées {
        Métadonnées {
            issuer: "https://idp.mindlog.today".into(),
            authorization_endpoint: "https://idp.mindlog.today/oauth/authorize".into(),
            token_endpoint: "https://idp.mindlog.today/oauth/token".into(),
            registration_endpoint: "https://idp.mindlog.today/oauth/register".into(),
            revocation_endpoint: "https://idp.mindlog.today/oauth/revoke".into(),
            userinfo_endpoint: "https://idp.mindlog.today/oauth/userinfo".into(),
        }
    }

    #[test]
    fn métadonnées_vérifiées() {
        assert!(vérifier_métadonnées(&méta()).is_ok());
        let mut m = méta();
        m.issuer = "https://idp.ailleurs.fr".into();
        assert!(vérifier_métadonnées(&m).is_err());
        let mut m = méta();
        m.token_endpoint = "https://idp.mindlog.today.evil.fr/oauth/token".into();
        assert!(vérifier_métadonnées(&m).is_err());
    }

    #[test]
    fn demande_d_autorisation() {
        let u = adresse_autorisation(&méta(), "mc_abc", 47231, "DEFI", "st", "no");
        assert!(u.starts_with("https://idp.mindlog.today/oauth/authorize?response_type=code&"));
        assert!(u.contains("client_id=mc_abc"));
        assert!(u.contains("redirect_uri=http%3A%2F%2F127.0.0.1%3A47231%2Fcallback"));
        assert!(u.contains("code_challenge_method=S256"));
        assert!(u.contains("scope=openid%20mindlog%3Aprofile"));
        let corps: serde_json::Value = serde_json::from_str(&corps_enregistrement()).unwrap();
        let r = corps["redirect_uris"].as_array().unwrap();
        assert_eq!(r.len(), 10, "plafond de l'IdP");
        assert_eq!(r[0], "http://127.0.0.1:47231/callback");
        assert_eq!(corps["token_endpoint_auth_method"], "none");
        assert_eq!(formulaire(&[("a b", "x&y=z")]), "a%20b=x%26y%3Dz");
    }

    #[test]
    fn retour_du_navigateur() {
        assert_eq!(
            lire_retour("GET /callback?code=c%2Fd&state=s1 HTTP/1.1", "s1"),
            Retour::Code("c/d".into())
        );
        assert_eq!(
            lire_retour("GET /callback?error=access_denied&state=s1 HTTP/1.1", "s1"),
            Retour::Erreur("access_denied".into())
        );
        // State étranger, autre chemin, favicon : on attend encore.
        assert_eq!(
            lire_retour("GET /callback?code=c&state=autre HTTP/1.1", "s1"),
            Retour::Autre
        );
        assert_eq!(
            lire_retour("GET /callback?code=c HTTP/1.1", "s1"),
            Retour::Autre
        );
        assert_eq!(
            lire_retour("GET /favicon.ico HTTP/1.1", "s1"),
            Retour::Autre
        );
        assert_eq!(
            lire_retour("POST /callback?code=c&state=s1 HTTP/1.1", "s1"),
            Retour::Autre
        );
    }

    #[test]
    fn réponses_lues() {
        let j = jetons_de(
            r#"{"access_token":"a","refresh_token":"r","token_type":"Bearer","expires_in":3600,"scope":"openid mindlog:profile"}"#,
        )
        .unwrap();
        assert_eq!((j.accès.as_str(), j.durée), ("a", 3600));
        assert_eq!(j.rafraîchissement.as_deref(), Some("r"));
        let i =
            identité_de(r#"{"sub":"42","name":"jacques","email":"j@x.fr","email_verified":true}"#)
                .unwrap();
        assert_eq!((i.sub.as_str(), i.handle.as_str()), ("42", "jacques"));
        assert!(i.email_vérifié);
        assert_eq!(identité_de(r#"{"sub":42}"#).unwrap().sub, "42");
        assert!(identité_de("{}").is_none());
        let c = Compte {
            sub: "42".into(),
            scope: "openid mindlog:profile".into(),
            ..Default::default()
        };
        assert!(c.connecté() && c.a_le_scope("mindlog:profile") && !c.a_le_scope("mindlog:agenda"));
        assert!(
            motif(
                400,
                r#"{"error":"invalid_grant","error_description":"PKCE"}"#
            )
            .contains("PKCE")
        );
    }

    /// Le retour sur la boucle locale : une requête étrangère ignorée, puis
    /// le code reçu et la page rendue.
    #[tokio::test]
    async fn écoute_de_la_boucle_locale() {
        let l = tokio::net::TcpListener::bind(("127.0.0.1", 0))
            .await
            .unwrap();
        let port = l.local_addr().unwrap().port();
        let arrêt = AtomicBool::new(false);
        let client = tokio::spawn(async move {
            let mut lu = Vec::new();
            for req in [
                "GET /favicon.ico HTTP/1.1\r\n\r\n",
                "GET /callback?code=abc&state=s1 HTTP/1.1\r\nHost: x\r\n\r\n",
            ] {
                let mut s = tokio::net::TcpStream::connect(("127.0.0.1", port))
                    .await
                    .unwrap();
                s.write_all(req.as_bytes()).await.unwrap();
                let mut r = String::new();
                s.read_to_string(&mut r).await.unwrap();
                lu.push(r);
            }
            lu
        });
        let code = attendre_retour(l, "s1", &arrêt, Duration::from_secs(10))
            .await
            .unwrap();
        assert_eq!(code, "abc");
        let lu = client.await.unwrap();
        assert!(lu[0].starts_with("HTTP/1.1 404"));
        assert!(lu[1].starts_with("HTTP/1.1 200"));
        // Arrêt levé : l'attente cesse.
        let l = tokio::net::TcpListener::bind(("127.0.0.1", 0))
            .await
            .unwrap();
        let arrêt = AtomicBool::new(true);
        assert!(
            attendre_retour(l, "s1", &arrêt, Duration::from_secs(10))
                .await
                .is_err()
        );
    }
}
