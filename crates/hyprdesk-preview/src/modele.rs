//! Modèle 3D d'un fichier GLB (glTF 2.0 binaire), lu pour le Coup d'œil :
//! ses surfaces posées dans la scène, leurs couleurs et leurs textures.
//!
//! Le fichier vient de n'importe où : rien n'y est cru sur parole. Chaque
//! décalage est vérifié, le nombre de triangles et la taille des textures
//! sont bornés, et rien n'est lu hors du fichier (une texture ou un tampon
//! externe manque, c'est tout).
//!
//! La scène est montrée au repos : animations et déformations (« morph
//! targets ») ne sont pas jouées, un squelette est posé dans sa pose de
//! départ. Le dessin est dans [`crate::rendu3d`].

use std::path::Path;

use serde::Deserialize;

/// Fichier le plus gros qu'on lit.
pub const OCTETS_MAX: u64 = 512 << 20;
/// Triangles au-delà desquels le modèle n'est pas montré.
pub const TRIANGLES_MAX: usize = 4_000_000;
/// Côté au-delà duquel une texture est réduite.
const TEXTURE_MAX: u32 = 1024;
/// Côté au-delà duquel une texture n'est pas décodée.
const TEXTURE_LUE_MAX: u32 = 16_384;
/// Textures décodées au plus ; les suivantes laissent la couleur seule.
const TEXTURES_MAX: usize = 256;

pub type V3 = [f32; 3];

/// Pourquoi un modèle n'est pas montré.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Refus {
    Illisible,
    TropLourd,
    /// Une extension dont le fichier ne peut se passer.
    Extension(String),
    /// Ni maillage ni triangle.
    Vide,
    /// L'aperçu a été quitté.
    Abandonné,
}

impl Refus {
    pub fn note(&self) -> String {
        match self {
            Refus::TropLourd => crate::i18n::tr("Modèle trop lourd pour l'aperçu.").to_string(),
            Refus::Extension(e) => crate::tr!(
                "Aperçu indisponible : ce modèle utilise {extension}, non pris en charge.",
                extension = e
            ),
            Refus::Vide => crate::i18n::tr("Ce modèle ne contient aucune surface.").to_string(),
            Refus::Illisible | Refus::Abandonné => {
                crate::i18n::tr("Modèle 3D illisible.").to_string()
            }
        }
    }
}

/// Une texture et ses réductions de moitié en moitié, en sRGB.
pub struct Texture {
    pub niveaux: Vec<Niveau>,
}

pub struct Niveau {
    pub largeur: u32,
    pub hauteur: u32,
    pub rgba: Vec<u8>,
}

/// Une texture appliquée : laquelle, et `KHR_texture_transform`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Pose {
    pub texture: usize,
    pub décalage: [f32; 2],
    pub échelle: [f32; 2],
    pub rotation: f32,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Opacité {
    Opaque,
    /// Troué sous ce seuil.
    Masque(f32),
    Mélange,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Matière {
    /// Couleur linéaire et opacité.
    pub couleur: [f32; 4],
    pub texture: Option<Pose>,
    pub émission: V3,
    pub texture_émission: Option<Pose>,
    pub rugosité: f32,
    pub métal: f32,
    pub opacité: Opacité,
    pub deux_faces: bool,
    /// Sans éclairage (`KHR_materials_unlit`).
    pub plate: bool,
}

impl Default for Matière {
    fn default() -> Self {
        Matière {
            couleur: [1.0; 4],
            texture: None,
            émission: [0.0; 3],
            texture_émission: None,
            rugosité: 1.0,
            métal: 1.0,
            opacité: Opacité::Opaque,
            deux_faces: false,
            plate: false,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Sommet {
    pub position: V3,
    pub normale: V3,
    pub uv: [f32; 2],
    /// Couleur linéaire du sommet, multipliée à celle de la matière.
    pub couleur: [f32; 4],
}

/// Un modèle prêt à dessiner, dans le repère de la scène.
pub struct Modèle {
    pub sommets: Vec<Sommet>,
    /// Sommets d'un triangle, et sa matière.
    pub triangles: Vec<([u32; 3], u32)>,
    pub matières: Vec<Matière>,
    pub textures: Vec<Texture>,
    pub centre: V3,
    /// Du centre au sommet le plus lointain ; jamais nul.
    pub rayon: f32,
    /// Autour de la verticale du centre : rayon, et demi-hauteur.
    pub étendue: [f32; 2],
}

impl std::fmt::Debug for Modèle {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Modèle({} triangles)", self.triangles.len())
    }
}

// ---- Le JSON du fichier : ce qu'on en lit ----

fn un() -> f32 {
    1.0
}
fn blanc() -> [f32; 4] {
    [1.0; 4]
}
fn demi() -> f32 {
    0.5
}

#[derive(Deserialize, Default)]
#[serde(default, rename_all = "camelCase")]
struct Gltf {
    scene: Option<usize>,
    scenes: Vec<Scène>,
    nodes: Vec<Nœud>,
    meshes: Vec<Maillage>,
    skins: Vec<Peau>,
    accessors: Vec<Accès>,
    buffer_views: Vec<VueTampon>,
    materials: Vec<MatièreLue>,
    textures: Vec<TextureLue>,
    images: Vec<ImageLue>,
    extensions_required: Vec<String>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct Scène {
    nodes: Vec<usize>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct Nœud {
    children: Vec<usize>,
    mesh: Option<usize>,
    skin: Option<usize>,
    matrix: Option<[f32; 16]>,
    translation: Option<V3>,
    rotation: Option<[f32; 4]>,
    scale: Option<V3>,
}

#[derive(Deserialize)]
struct Maillage {
    primitives: Vec<Primitive>,
}

#[derive(Deserialize)]
struct Primitive {
    attributes: Attributs,
    indices: Option<usize>,
    material: Option<usize>,
    mode: Option<u32>,
}

#[derive(Deserialize, Default)]
#[serde(default, rename_all = "UPPERCASE")]
struct Attributs {
    position: Option<usize>,
    normal: Option<usize>,
    texcoord_0: Option<usize>,
    texcoord_1: Option<usize>,
    color_0: Option<usize>,
    joints_0: Option<usize>,
    weights_0: Option<usize>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Peau {
    inverse_bind_matrices: Option<usize>,
    joints: Vec<usize>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Accès {
    buffer_view: Option<usize>,
    #[serde(default)]
    byte_offset: usize,
    component_type: u32,
    #[serde(default)]
    normalized: bool,
    count: usize,
    #[serde(rename = "type")]
    forme: String,
    sparse: Option<Épars>,
}

#[derive(Deserialize)]
struct Épars {
    count: usize,
    indices: ÉparsIndices,
    values: ÉparsValeurs,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ÉparsIndices {
    buffer_view: usize,
    #[serde(default)]
    byte_offset: usize,
    component_type: u32,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ÉparsValeurs {
    buffer_view: usize,
    #[serde(default)]
    byte_offset: usize,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct VueTampon {
    buffer: usize,
    #[serde(default)]
    byte_offset: usize,
    byte_length: usize,
    byte_stride: Option<usize>,
}

#[derive(Deserialize, Default)]
#[serde(default, rename_all = "camelCase")]
struct MatièreLue {
    pbr_metallic_roughness: Pbr,
    emissive_factor: V3,
    emissive_texture: Option<Réf>,
    alpha_mode: Option<String>,
    #[serde(default = "demi")]
    alpha_cutoff: f32,
    double_sided: bool,
    extensions: ExtMatière,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct ExtMatière {
    #[serde(rename = "KHR_materials_unlit")]
    plate: Option<serde_json::Value>,
    #[serde(rename = "KHR_materials_emissive_strength")]
    force: Option<Force>,
    #[serde(rename = "KHR_materials_pbrSpecularGlossiness")]
    brillance: Option<Brillance>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Force {
    #[serde(default = "un")]
    emissive_strength: f32,
}

/// L'ancienne description des matières : sa couleur et sa texture diffuses.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Brillance {
    #[serde(default = "blanc")]
    diffuse_factor: [f32; 4],
    diffuse_texture: Option<Réf>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Pbr {
    #[serde(default = "blanc")]
    base_color_factor: [f32; 4],
    base_color_texture: Option<Réf>,
    #[serde(default = "un")]
    metallic_factor: f32,
    #[serde(default = "un")]
    roughness_factor: f32,
    metallic_roughness_texture: Option<serde_json::Value>,
}

impl Default for Pbr {
    fn default() -> Self {
        Pbr {
            base_color_factor: blanc(),
            base_color_texture: None,
            metallic_factor: 1.0,
            roughness_factor: 1.0,
            metallic_roughness_texture: None,
        }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Réf {
    index: usize,
    #[serde(default)]
    tex_coord: u32,
    #[serde(default)]
    extensions: ExtRéf,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct ExtRéf {
    #[serde(rename = "KHR_texture_transform")]
    pose: Option<PoseLue>,
}

#[derive(Deserialize)]
struct PoseLue {
    #[serde(default)]
    offset: [f32; 2],
    #[serde(default)]
    rotation: f32,
    scale: Option<[f32; 2]>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct TextureLue {
    source: Option<usize>,
    extensions: ExtTexture,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct ExtTexture {
    #[serde(rename = "EXT_texture_webp")]
    webp: Option<SourceWebp>,
}

#[derive(Deserialize)]
struct SourceWebp {
    source: usize,
}

#[derive(Deserialize, Default)]
#[serde(default, rename_all = "camelCase")]
struct ImageLue {
    buffer_view: Option<usize>,
}

/// Extensions dont un fichier peut dire ne pas se passer, et qu'on lit (ou
/// dont l'absence ne change que l'aspect).
const CONNUES: &[&str] = &[
    "KHR_mesh_quantization",
    "KHR_texture_transform",
    "KHR_materials_unlit",
    "KHR_materials_emissive_strength",
    "KHR_materials_pbrSpecularGlossiness",
    "KHR_materials_clearcoat",
    "KHR_materials_ior",
    "KHR_materials_iridescence",
    "KHR_materials_anisotropy",
    "KHR_materials_sheen",
    "KHR_materials_specular",
    "KHR_materials_transmission",
    "KHR_materials_volume",
    "KHR_materials_variants",
    "KHR_lights_punctual",
    "EXT_texture_webp",
];

// ---- Matrices 4 × 4, colonne par colonne comme glTF ----

type M4 = [f32; 16];
const UNITÉ: M4 = [
    1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0,
];

fn produit(a: &M4, b: &M4) -> M4 {
    std::array::from_fn(|i| {
        let (c, l) = (i / 4, i % 4);
        (0..4).map(|k| a[k * 4 + l] * b[c * 4 + k]).sum()
    })
}

fn point(m: &M4, p: V3) -> V3 {
    std::array::from_fn(|l| m[l] * p[0] + m[4 + l] * p[1] + m[8 + l] * p[2] + m[12 + l])
}

pub(crate) fn vectoriel(a: V3, b: V3) -> V3 {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

pub(crate) fn scalaire(a: V3, b: V3) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

pub(crate) fn moins(a: V3, b: V3) -> V3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

pub(crate) fn unitaire(a: V3) -> V3 {
    let n = scalaire(a, a).sqrt();
    if n > 0.0 && n.is_finite() {
        a.map(|x| x / n)
    } else {
        [0.0, 0.0, 1.0]
    }
}

fn colonnes(m: &M4) -> [V3; 3] {
    [[m[0], m[1], m[2]], [m[4], m[5], m[6]], [m[8], m[9], m[10]]]
}

/// Une normale suit les cofacteurs : juste aussi sous une échelle inégale.
fn normale(m: &M4, n: V3) -> V3 {
    let [a, b, c] = colonnes(m);
    let (x, y, z) = (vectoriel(b, c), vectoriel(c, a), vectoriel(a, b));
    std::array::from_fn(|i| x[i] * n[0] + y[i] * n[1] + z[i] * n[2])
}

fn déterminant(m: &M4) -> f32 {
    let [a, b, c] = colonnes(m);
    scalaire(a, vectoriel(b, c))
}

impl Nœud {
    fn locale(&self) -> M4 {
        if let Some(m) = self.matrix {
            return m;
        }
        let t = self.translation.unwrap_or_default();
        let [x, y, z, w] = self.rotation.unwrap_or([0.0, 0.0, 0.0, 1.0]);
        let [sx, sy, sz] = self.scale.unwrap_or([1.0; 3]);
        [
            (1.0 - 2.0 * (y * y + z * z)) * sx,
            2.0 * (x * y + z * w) * sx,
            2.0 * (x * z - y * w) * sx,
            0.0,
            2.0 * (x * y - z * w) * sy,
            (1.0 - 2.0 * (x * x + z * z)) * sy,
            2.0 * (y * z + x * w) * sy,
            0.0,
            2.0 * (x * z + y * w) * sz,
            2.0 * (y * z - x * w) * sz,
            (1.0 - 2.0 * (x * x + y * y)) * sz,
            0.0,
            t[0],
            t[1],
            t[2],
            1.0,
        ]
    }
}

// ---- Lecture ----

/// Lit un fichier `.glb` ; abandonné dès que `garder` devient faux.
pub fn lire(path: &Path, garder: &dyn Fn() -> bool) -> Result<Modèle, Refus> {
    use std::io::Read;
    let f = std::fs::File::open(path).map_err(|_| Refus::Illisible)?;
    let mut o = Vec::new();
    f.take(OCTETS_MAX + 1)
        .read_to_end(&mut o)
        .map_err(|_| Refus::Illisible)?;
    if o.len() as u64 > OCTETS_MAX {
        return Err(Refus::TropLourd);
    }
    décoder(&o, garder)
}

fn u32_à(o: &[u8], i: usize) -> Option<u32> {
    let b = o.get(i..i.checked_add(4)?)?;
    Some(u32::from_le_bytes(b.try_into().ok()?))
}

/// Les morceaux JSON et BIN d'un GLB (version 2).
fn morceaux(o: &[u8]) -> Option<(&[u8], &[u8])> {
    if o.get(..4)? != b"glTF" || u32_à(o, 4)? != 2 {
        return None;
    }
    let (mut json, mut bin) = (None, None);
    let mut i = 12;
    while let (Some(n), Some(genre)) = (u32_à(o, i), u32_à(o, i + 4)) {
        let fin = (i + 8).checked_add(n as usize)?;
        let m = o.get(i + 8..fin)?;
        match genre {
            0x4E4F_534A if json.is_none() => json = Some(m),
            0x004E_4942 if bin.is_none() => bin = Some(m),
            _ => {}
        }
        i = fin;
    }
    Some((json?, bin.unwrap_or_default()))
}

/// Le modèle d'un GLB en mémoire.
pub fn décoder(o: &[u8], garder: &dyn Fn() -> bool) -> Result<Modèle, Refus> {
    let (json, bin) = morceaux(o).ok_or(Refus::Illisible)?;
    let g: Gltf = serde_json::from_slice(json).map_err(|_| Refus::Illisible)?;
    if let Some(e) = g
        .extensions_required
        .iter()
        .find(|e| !CONNUES.contains(&e.as_str()))
    {
        return Err(Refus::Extension(e.clone()));
    }
    let src = Source { g: &g, bin };
    let globales = globales(&g);
    let mut m = Modèle {
        sommets: Vec::new(),
        triangles: Vec::new(),
        matières: g.materials.iter().map(|x| matière(&g, x)).collect(),
        textures: Vec::new(),
        centre: [0.0; 3],
        rayon: 1.0,
        étendue: [1.0; 2],
    };
    // La matière d'une primitive qui n'en a pas.
    let défaut = m.matières.len() as u32;
    m.matières.push(Matière {
        métal: 0.0,
        ..Default::default()
    });
    for (i, globale) in globales.iter().enumerate() {
        let (Some(globale), n) = (globale, &g.nodes[i]) else {
            continue;
        };
        let Some(maillage) = n.mesh.and_then(|k| g.meshes.get(k)) else {
            continue;
        };
        let os = n
            .skin
            .and_then(|k| g.skins.get(k))
            .map(|s| src.os(s, &globales));
        for p in &maillage.primitives {
            if !garder() {
                return Err(Refus::Abandonné);
            }
            src.primitive(p, globale, os.as_deref(), défaut, &mut m)?;
        }
    }
    if m.triangles.is_empty() {
        return Err(Refus::Vide);
    }
    m.cadrer();
    if !(m.rayon.is_finite() && m.centre.iter().all(|x| x.is_finite())) {
        return Err(Refus::Illisible);
    }
    src.textures(&mut m, garder)?;
    Ok(m)
}

/// La matrice de chaque nœud de la scène ; `None` : hors de la scène. Un
/// nœud n'est posé qu'une fois : un cycle s'arrête là.
fn globales(g: &Gltf) -> Vec<Option<M4>> {
    let mut v: Vec<Option<M4>> = vec![None; g.nodes.len()];
    let racines: Vec<usize> = match g.scenes.get(g.scene.unwrap_or(0)) {
        Some(s) => s.nodes.clone(),
        // Sans scène : les nœuds qui ne sont l'enfant de personne.
        None => {
            let mut enfant = vec![false; g.nodes.len()];
            for c in g.nodes.iter().flat_map(|n| &n.children) {
                if let Some(e) = enfant.get_mut(*c) {
                    *e = true;
                }
            }
            (0..g.nodes.len()).filter(|i| !enfant[*i]).collect()
        }
    };
    let mut pile: Vec<(usize, M4)> = racines.into_iter().map(|r| (r, UNITÉ)).collect();
    while let Some((i, parent)) = pile.pop() {
        let Some(n) = g.nodes.get(i).filter(|_| v[i].is_none()) else {
            continue;
        };
        let m = produit(&parent, &n.locale());
        v[i] = Some(m);
        pile.extend(n.children.iter().map(|c| (*c, m)));
    }
    v
}

fn pose(r: &Option<Réf>) -> Option<Pose> {
    let r = r.as_ref()?;
    let p = r.extensions.pose.as_ref();
    Some(Pose {
        texture: r.index,
        décalage: p.map_or([0.0; 2], |p| p.offset),
        échelle: p.and_then(|p| p.scale).unwrap_or([1.0; 2]),
        rotation: p.map_or(0.0, |p| p.rotation),
    })
}

fn matière(g: &Gltf, x: &MatièreLue) -> Matière {
    let existe = |p: Option<Pose>| p.filter(|p| p.texture < g.textures.len());
    let pbr = &x.pbr_metallic_roughness;
    let force = x
        .extensions
        .force
        .as_ref()
        .map_or(1.0, |f| f.emissive_strength);
    let (couleur, texture, métal) = match &x.extensions.brillance {
        Some(b) => (b.diffuse_factor, pose(&b.diffuse_texture), 0.0),
        // Une texture dit où est le métal : on n'en lit pas le détail, à
        // moitié métal partout vaut mieux que tout métal.
        None => (
            pbr.base_color_factor,
            pose(&pbr.base_color_texture),
            if pbr.metallic_roughness_texture.is_some() {
                pbr.metallic_factor * 0.3
            } else {
                pbr.metallic_factor
            },
        ),
    };
    Matière {
        couleur,
        texture: existe(texture),
        émission: x.emissive_factor.map(|e| e * force),
        texture_émission: existe(pose(&x.emissive_texture)),
        rugosité: pbr.roughness_factor.clamp(0.0, 1.0),
        métal: métal.clamp(0.0, 1.0),
        opacité: match x.alpha_mode.as_deref() {
            Some("MASK") => Opacité::Masque(x.alpha_cutoff),
            Some("BLEND") => Opacité::Mélange,
            _ => Opacité::Opaque,
        },
        deux_faces: x.double_sided,
        plate: x.extensions.plate.is_some(),
    }
}

fn taille_de(composante: u32) -> Option<usize> {
    Some(match composante {
        5120 | 5121 => 1,
        5122 | 5123 => 2,
        5125 | 5126 => 4,
        _ => return None,
    })
}

fn nombre_de(forme: &str) -> Option<usize> {
    Some(match forme {
        "SCALAR" => 1,
        "VEC2" => 2,
        "VEC3" => 3,
        "VEC4" => 4,
        "MAT4" => 16,
        _ => return None,
    })
}

/// Une composante lue, ramenée à [-1, 1] si elle est « normalisée ».
fn composante(b: &[u8], genre: u32, normalisée: bool) -> f32 {
    let (v, max) = match genre {
        5120 => (f32::from(b[0] as i8), 127.0),
        5121 => (f32::from(b[0]), 255.0),
        5122 => (f32::from(i16::from_le_bytes([b[0], b[1]])), 32767.0),
        5123 => (f32::from(u16::from_le_bytes([b[0], b[1]])), 65535.0),
        5125 => (u32::from_le_bytes([b[0], b[1], b[2], b[3]]) as f32, 1.0),
        _ => (f32::from_le_bytes([b[0], b[1], b[2], b[3]]), 1.0),
    };
    if normalisée { (v / max).max(-1.0) } else { v }
}

struct Source<'a> {
    g: &'a Gltf,
    bin: &'a [u8],
}

/// Les valeurs d'un accès, `n` par élément.
struct Valeurs {
    n: usize,
    v: Vec<f32>,
}

impl Valeurs {
    fn get<const N: usize>(&self, i: usize, sinon: f32) -> [f32; N] {
        std::array::from_fn(|k| {
            if k < self.n {
                self.v.get(i * self.n + k).copied().unwrap_or(sinon)
            } else {
                sinon
            }
        })
    }
}

impl<'a> Source<'a> {
    /// Les octets d'une vue de tampon : du morceau BIN seul (tampon 0).
    fn vue(&self, i: usize) -> Option<(&'a [u8], &'a VueTampon)> {
        let v = self.g.buffer_views.get(i).filter(|v| v.buffer == 0)?;
        let fin = v.byte_offset.checked_add(v.byte_length)?;
        Some((self.bin.get(v.byte_offset..fin)?, v))
    }

    /// Chaque élément d'un accès, octets bruts ; vérifié avant la lecture.
    fn éléments(&self, a: &Accès, large: usize) -> Option<impl Iterator<Item = &'a [u8]>> {
        let (o, v) = self.vue(a.buffer_view?)?;
        // Un pas plus court ferait d'un petit fichier une montagne d'éléments.
        let pas = v.byte_stride.unwrap_or(0).max(large);
        let o = o.get(a.byte_offset..)?;
        let besoin = match a.count {
            0 => 0,
            n => (n - 1).checked_mul(pas)?.checked_add(large)?,
        };
        (besoin <= o.len()).then(|| (0..a.count).map(move |i| &o[i * pas..i * pas + large]))
    }

    fn valeurs(&self, i: usize) -> Option<Valeurs> {
        let a = self.g.accessors.get(i)?;
        let (n, t) = (nombre_de(&a.forme)?, taille_de(a.component_type)?);
        let lire = |e: &[u8], v: &mut Vec<f32>| {
            v.extend(
                e.chunks_exact(t)
                    .map(|c| composante(c, a.component_type, a.normalized)),
            );
        };
        let mut v = Vec::new();
        if a.buffer_view.is_some() {
            for e in self.éléments(a, n * t)? {
                lire(e, &mut v);
            }
        } else {
            // Des zéros, que les valeurs éparses complètent.
            if a.count > TRIANGLES_MAX * 3 {
                return None;
            }
            v.resize(a.count * n, 0.0);
        }
        if let Some(s) = &a.sparse {
            let ti = taille_de(s.indices.component_type)?;
            let (oi, _) = self.vue(s.indices.buffer_view)?;
            let (ov, _) = self.vue(s.values.buffer_view)?;
            let oi = oi.get(s.indices.byte_offset..)?;
            let ov = ov.get(s.values.byte_offset..)?;
            for (ci, cv) in oi
                .chunks_exact(ti)
                .zip(ov.chunks_exact(n * t))
                .take(s.count)
            {
                let k = entier(ci, s.indices.component_type) as usize;
                let mut e = Vec::with_capacity(n);
                lire(cv, &mut e);
                let début = k.checked_mul(n)?;
                v.get_mut(début..début.checked_add(n)?)?.copy_from_slice(&e);
            }
        }
        Some(Valeurs { n, v })
    }

    fn indices(&self, i: usize) -> Option<Vec<u32>> {
        let a = self.g.accessors.get(i)?;
        let t = taille_de(a.component_type).filter(|_| a.forme == "SCALAR")?;
        Some(
            self.éléments(a, t)?
                .map(|e| entier(e, a.component_type))
                .collect(),
        )
    }

    /// Les matrices d'un squelette au repos.
    fn os(&self, s: &Peau, globales: &[Option<M4>]) -> Vec<M4> {
        let inverses = s.inverse_bind_matrices.and_then(|i| self.valeurs(i));
        s.joints
            .iter()
            .enumerate()
            .map(|(k, j)| {
                let g = globales.get(*j).copied().flatten().unwrap_or(UNITÉ);
                match &inverses {
                    Some(v) if v.n == 16 && (k + 1) * 16 <= v.v.len() => {
                        produit(&g, &v.get::<16>(k, 0.0))
                    }
                    _ => g,
                }
            })
            .collect()
    }

    fn primitive(
        &self,
        p: &Primitive,
        globale: &M4,
        os: Option<&[M4]>,
        défaut: u32,
        m: &mut Modèle,
    ) -> Result<(), Refus> {
        let mode = p.mode.unwrap_or(4);
        // Points et lignes n'ont pas de surface.
        if !(4..=6).contains(&mode) {
            return Ok(());
        }
        let a = &p.attributes;
        let lu = |i: Option<usize>| i.and_then(|i| self.valeurs(i));
        let Some(i_positions) = a.position else {
            return Ok(());
        };
        let positions = self
            .valeurs(i_positions)
            .filter(|v| v.n == 3)
            .ok_or(Refus::Illisible)?;
        let n = positions.v.len() / 3;
        let liste = match p.indices {
            Some(i) => self.indices(i).ok_or(Refus::Illisible)?,
            None => (0..n as u32).collect(),
        };
        let nombre = match mode {
            4 => liste.len() / 3,
            _ => liste.len().saturating_sub(2),
        };
        if m.triangles.len() + nombre > TRIANGLES_MAX || m.sommets.len() + n > TRIANGLES_MAX * 3 {
            return Err(Refus::TropLourd);
        }
        let matière = p
            .material
            .filter(|k| *k < défaut as usize)
            .map_or(défaut, |k| k as u32);
        // Les coordonnées de la texture de couleur.
        let jeu = p
            .material
            .and_then(|k| self.g.materials.get(k))
            .and_then(|x| x.pbr_metallic_roughness.base_color_texture.as_ref())
            .map_or(0, |r| r.tex_coord);
        let uv = lu(if jeu == 1 { a.texcoord_1 } else { a.texcoord_0 }).filter(|v| v.n == 2);
        let normales = lu(a.normal).filter(|v| v.n == 3);
        let couleurs = lu(a.color_0).filter(|v| v.n >= 3);
        let peau = os.and_then(|os| {
            let (j, w) = (lu(a.joints_0)?, lu(a.weights_0)?);
            (j.n == 4 && w.n == 4).then_some((os, j, w))
        });
        let mut miroir = déterminant(globale) < 0.0;
        let sommet = |i: usize| {
            // Un sommet à squelette suit ses os, pas son nœud.
            let mat = match &peau {
                Some((os, j, w)) => {
                    let (j, w) = (j.get::<4>(i, 0.0), w.get::<4>(i, 0.0));
                    let mut s = [0.0; 16];
                    for (j, w) in j.iter().zip(w) {
                        if let Some(o) = os.get(*j as usize).filter(|_| w != 0.0) {
                            for (a, b) in s.iter_mut().zip(o) {
                                *a += b * w;
                            }
                        }
                    }
                    s
                }
                None => *globale,
            };
            Sommet {
                position: point(&mat, positions.get(i, 0.0)),
                normale: normales
                    .as_ref()
                    .map_or([0.0; 3], |v| unitaire(normale(&mat, v.get(i, 0.0)))),
                uv: uv.as_ref().map_or([0.0; 2], |v| v.get(i, 0.0)),
                couleur: couleurs.as_ref().map_or([1.0; 4], |v| v.get(i, 1.0)),
            }
        };
        if let Some((os, ..)) = &peau {
            miroir = os.first().is_some_and(|o| déterminant(o) < 0.0);
        }
        let triangle = |t: usize| -> Option<[u32; 3]> {
            let k = match mode {
                4 => [3 * t, 3 * t + 1, 3 * t + 2],
                // Une bande : un triangle sur deux est retourné.
                5 if t % 2 == 1 => [t + 1, t, t + 2],
                5 => [t, t + 1, t + 2],
                _ => [0, t + 1, t + 2],
            };
            let mut s = k.map(|k| liste[k]);
            if miroir {
                s.swap(1, 2);
            }
            s.iter().all(|i| (*i as usize) < n).then_some(s)
        };
        let base = m.sommets.len() as u32;
        if normales.is_some() {
            m.sommets.extend((0..n).map(sommet));
            m.triangles.extend(
                (0..nombre)
                    .filter_map(triangle)
                    .map(|s| (s.map(|i| base + i), matière)),
            );
        } else {
            // Sans normales, des facettes : chaque triangle a les siennes.
            for s in (0..nombre).filter_map(triangle) {
                let mut s = s.map(|i| sommet(i as usize));
                let [a, b, c] = s.map(|s| s.position);
                let nf = unitaire(vectoriel(moins(b, a), moins(c, a)));
                for s in &mut s {
                    s.normale = nf;
                }
                let i = m.sommets.len() as u32;
                m.sommets.extend(s);
                m.triangles.push(([i, i + 1, i + 2], matière));
            }
        }
        Ok(())
    }

    /// Décode les images utilisées ; une texture illisible ou externe
    /// laisse la couleur seule.
    fn textures(&self, m: &mut Modèle, garder: &dyn Fn() -> bool) -> Result<(), Refus> {
        let mut faites: Vec<Option<Option<usize>>> = vec![None; self.g.textures.len()];
        for k in 0..m.matières.len() {
            let x = &m.matières[k];
            let mut poses = [x.texture, x.texture_émission];
            for p in &mut poses {
                let Some(pose) = p else { continue };
                if !garder() {
                    return Err(Refus::Abandonné);
                }
                let i = *faites[pose.texture].get_or_insert_with(|| {
                    if m.textures.len() >= TEXTURES_MAX {
                        return None;
                    }
                    let t = self.texture(&self.g.textures[pose.texture])?;
                    m.textures.push(t);
                    Some(m.textures.len() - 1)
                });
                match i {
                    Some(i) => pose.texture = i,
                    None => *p = None,
                }
            }
            let x = &mut m.matières[k];
            // Sa texture d'émission manque : tout le modèle brillerait.
            if x.texture_émission.is_some() && poses[1].is_none() {
                x.émission = [0.0; 3];
            }
            [x.texture, x.texture_émission] = poses;
        }
        Ok(())
    }

    fn texture(&self, t: &TextureLue) -> Option<Texture> {
        let i = t.extensions.webp.as_ref().map(|w| w.source).or(t.source)?;
        let (o, _) = self.vue(self.g.images.get(i)?.buffer_view?)?;
        let mut r = image::ImageReader::new(std::io::Cursor::new(o))
            .with_guessed_format()
            .ok()?;
        let mut bornes = image::Limits::default();
        bornes.max_image_width = Some(TEXTURE_LUE_MAX);
        bornes.max_image_height = Some(TEXTURE_LUE_MAX);
        r.limits(bornes);
        let img = r.decode().ok()?;
        let img = if img.width().max(img.height()) > TEXTURE_MAX {
            img.thumbnail(TEXTURE_MAX, TEXTURE_MAX)
        } else {
            img
        };
        let mut img = img.to_rgba8();
        let mut niveaux = Vec::new();
        loop {
            let (w, h) = img.dimensions();
            let suite = (w > 1 || h > 1)
                .then(|| image::imageops::thumbnail(&img, (w / 2).max(1), (h / 2).max(1)));
            niveaux.push(Niveau {
                largeur: w,
                hauteur: h,
                rgba: img.into_raw(),
            });
            match suite {
                Some(s) => img = s,
                None => break,
            }
        }
        Some(Texture { niveaux })
    }
}

fn entier(b: &[u8], genre: u32) -> u32 {
    match genre {
        5121 => u32::from(b[0]),
        5123 => u32::from(u16::from_le_bytes([b[0], b[1]])),
        5125 => u32::from_le_bytes([b[0], b[1], b[2], b[3]]),
        // Un indice n'est ni signé ni décimal : hors de tout.
        _ => u32::MAX,
    }
}

impl Modèle {
    /// Le centre de la boîte du modèle, et le rayon autour de lui.
    fn cadrer(&mut self) {
        // Les sommets que rien ne dessine n'agrandissent pas le cadre.
        let vus = || {
            self.triangles
                .iter()
                .flat_map(|(t, _)| t)
                .map(|i| self.sommets[*i as usize].position)
        };
        let (mut bas, mut haut) = ([f32::INFINITY; 3], [f32::NEG_INFINITY; 3]);
        for p in vus() {
            for k in 0..3 {
                bas[k] = bas[k].min(p[k]);
                haut[k] = haut[k].max(p[k]);
            }
        }
        let centre: V3 = std::array::from_fn(|k| bas[k] / 2.0 + haut[k] / 2.0);
        let (r2, tour2) = vus().fold((0.0f32, 0.0f32), |(r2, t2), p| {
            let d = moins(p, centre);
            let t = d[0] * d[0] + d[2] * d[2];
            (r2.max(t + d[1] * d[1]), t2.max(t))
        });
        self.étendue = [tour2.sqrt(), haut[1] / 2.0 - bas[1] / 2.0];
        self.centre = centre;
        self.rayon = if r2 > 0.0 { r2.sqrt() } else { 1.0 };
    }
}

#[cfg(test)]
pub(crate) mod essais {
    use super::*;

    /// Un GLB d'un JSON et d'un morceau BIN.
    pub fn glb(json: &str, bin: &[u8]) -> Vec<u8> {
        let mut j = json.as_bytes().to_vec();
        j.resize(j.len().next_multiple_of(4), b' ');
        let mut b = bin.to_vec();
        b.resize(b.len().next_multiple_of(4), 0);
        let mut o = b"glTF".to_vec();
        o.extend(2u32.to_le_bytes());
        o.extend(((28 + j.len() + b.len()) as u32).to_le_bytes());
        o.extend((j.len() as u32).to_le_bytes());
        o.extend(b"JSON");
        o.extend(&j);
        o.extend((b.len() as u32).to_le_bytes());
        o.extend(b"BIN\0");
        o.extend(&b);
        o
    }

    pub fn flottants(v: &[f32]) -> Vec<u8> {
        v.iter().flat_map(|x| x.to_le_bytes()).collect()
    }

    /// Un carré de côté 2 face à +Z, rouge, indices sur 16 bits.
    pub fn carré(nœud: &str, matière: &str) -> Vec<u8> {
        let mut bin = flottants(&[
            -1.0, -1.0, 0.0, 1.0, -1.0, 0.0, 1.0, 1.0, 0.0, -1.0, 1.0, 0.0,
        ]);
        bin.extend([0u16, 1, 2, 0, 2, 3].iter().flat_map(|i| i.to_le_bytes()));
        glb(
            &format!(
                r#"{{"asset":{{"version":"2.0"}},"scene":0,"scenes":[{{"nodes":[0]}}],
                "nodes":[{{"mesh":0{nœud}}}],
                "meshes":[{{"primitives":[{{"attributes":{{"POSITION":0}},"indices":1,"material":0}}]}}],
                "materials":[{{"pbrMetallicRoughness":{{"baseColorFactor":[1,0,0,1],"metallicFactor":0}}{matière}}}],
                "buffers":[{{"byteLength":60}}],
                "bufferViews":[{{"buffer":0,"byteLength":48}},{{"buffer":0,"byteOffset":48,"byteLength":12}}],
                "accessors":[{{"bufferView":0,"componentType":5126,"count":4,"type":"VEC3"}},
                {{"bufferView":1,"componentType":5123,"count":6,"type":"SCALAR"}}]}}"#
            ),
            &bin,
        )
    }

    fn lu(o: &[u8]) -> Result<Modèle, Refus> {
        décoder(o, &|| true)
    }

    #[test]
    fn un_carré_posé_dans_la_scène() {
        let m = lu(&carré(r#","translation":[5,0,0],"scale":[2,2,2]"#, "")).unwrap();
        assert_eq!((m.triangles.len(), m.sommets.len()), (2, 6));
        assert_eq!(m.centre, [5.0, 0.0, 0.0]);
        assert!((m.rayon - 8f32.sqrt()).abs() < 1e-4);
        assert_eq!(m.sommets[0].normale, [0.0, 0.0, 1.0]);
        // Retourné par une échelle négative : ses faces restent dehors.
        let m = lu(&carré(r#","scale":[-1,1,1]"#, "")).unwrap();
        assert_eq!(m.sommets[0].normale, [0.0, 0.0, 1.0]);
    }

    #[test]
    fn un_nœud_qui_se_contient_ne_boucle_pas() {
        let m = lu(&carré(r#","children":[0,0,7]"#, "")).unwrap();
        assert_eq!(m.triangles.len(), 2);
    }

    #[test]
    fn refus_dits() {
        assert_eq!(lu(b"PK\x03\x04").unwrap_err(), Refus::Illisible);
        assert_eq!(lu(b"").unwrap_err(), Refus::Illisible);
        assert_eq!(lu(&glb("{}", &[])).unwrap_err(), Refus::Vide);
        let draco = r#"{"extensionsRequired":["KHR_draco_mesh_compression"]}"#;
        assert_eq!(
            lu(&glb(draco, &[])).unwrap_err(),
            Refus::Extension("KHR_draco_mesh_compression".into())
        );
        assert_eq!(
            décoder(&carré("", ""), &|| false).unwrap_err(),
            Refus::Abandonné
        );
    }

    /// Un fichier coupé, ou dont un octet ment, est refusé ou montré : il
    /// ne fait jamais tomber l'aperçu.
    #[test]
    fn fichier_abîmé_sans_panique() {
        let o = carré("", r#","emissiveTexture":{"index":3}"#);
        for n in 0..o.len() {
            let _ = lu(&o[..n]);
        }
        for i in 0..o.len() {
            for x in [0u8, 0xFF, b'9', b'-'] {
                let mut p = o.clone();
                p[i] = x;
                if let Ok(m) = lu(&p) {
                    let _ = crate::rendu3d::dessiner(&m, &Default::default(), 16, 16, 1, &|| true);
                }
            }
        }
    }
}
