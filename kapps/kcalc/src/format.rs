//! Nombres affichés : 12 chiffres significatifs, sans zéros inutiles ;
//! notation scientifique pour les très grands et les très petits.

const CHIFFRES: i32 = 12;

/// Nombre tel qu'il se relit dans une expression : pas de séparateur de
/// milliers, décimale selon `virgule`.
pub fn nombre(v: f64, virgule: bool) -> String {
    // −0 se montre 0.
    if v == 0.0 {
        return "0".into();
    }
    if !v.is_finite() {
        return "—".into();
    }
    let scientifique = format!("{:.*e}", (CHIFFRES - 1) as usize, v);
    let (mantisse, exposant) = scientifique.split_once('e').unwrap_or((&scientifique, "0"));
    let exp: i32 = exposant.parse().unwrap_or(0);
    let texte = if (-7..15).contains(&exp) {
        // Arrondi aux chiffres gardés, puis écrit en clair.
        let arrondi: f64 = scientifique.parse().unwrap_or(v);
        elaguer(&format!(
            "{:.*}",
            (CHIFFRES - 1 - exp).max(0) as usize,
            arrondi
        ))
        .to_string()
    } else {
        format!("{}e{exp}", elaguer(mantisse))
    };
    if virgule {
        texte.replace('.', ",")
    } else {
        texte
    }
}

/// Le même, les milliers séparés par une espace fine insécable (affichage).
pub fn lisible(v: f64, virgule: bool) -> String {
    let t = nombre(v, virgule);
    let debut = usize::from(t.starts_with('-'));
    let fin = t[debut..]
        .find(|c: char| !c.is_ascii_digit())
        .map_or(t.len(), |i| debut + i);
    let entiers = &t[debut..fin];
    if entiers.len() < 5 {
        return t;
    }
    let mut groupes = String::new();
    for (i, c) in entiers.chars().enumerate() {
        if i > 0 && (entiers.len() - i).is_multiple_of(3) {
            groupes.push(crate::analyse::MILLIERS);
        }
        groupes.push(c);
    }
    format!("{}{groupes}{}", &t[..debut], &t[fin..])
}

fn elaguer(s: &str) -> &str {
    if s.contains('.') {
        s.trim_end_matches('0').trim_end_matches('.')
    } else {
        s
    }
}
