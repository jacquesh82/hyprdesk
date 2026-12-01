//! Clés GSettings lues et écrites par `gsettings` (glib) : la base de
//! réglages que lisent GTK, le portail Settings (xdg-desktop-portal-gtk, qui
//! en tire `org.freedesktop.appearance` et le portail Lockdown) et nombre
//! d'applications. Sans `gsettings` ou sans le schéma : rien n'est lu, et une
//! écriture rend une erreur.

use std::process::{Command, Stdio};

/// La valeur d'une clé, telle que `gsettings get` l'écrit (`true`,
/// `uint32 30`, `'texte'`…). `None` : outil, schéma ou clé absents.
pub fn get(schema: &str, key: &str) -> Option<String> {
    let o = Command::new("gsettings")
        .args(["get", schema, key])
        .stderr(Stdio::null())
        .output()
        .ok()?;
    o.status
        .success()
        .then(|| String::from_utf8_lossy(&o.stdout).trim().to_string())
}

/// Écrit une clé (valeur au format GVariant : `true`, `30`, `'texte'`).
pub fn set(schema: &str, key: &str, value: &str) -> Result<(), String> {
    let o = Command::new("gsettings")
        .args(["set", schema, key, value])
        .output()
        .map_err(|e| format!("gsettings : {e}"))?;
    if o.status.success() {
        Ok(())
    } else {
        Err(format!(
            "gsettings {schema} {key} : {}",
            String::from_utf8_lossy(&o.stderr).trim()
        ))
    }
}

/// Un booléen lu (`true` / `false`).
pub fn get_bool(schema: &str, key: &str) -> Option<bool> {
    parse_bool(&get(schema, key)?)
}

/// Un entier lu (`30`, `uint32 30`, `-1`).
pub fn get_int(schema: &str, key: &str) -> Option<i64> {
    parse_int(&get(schema, key)?)
}

pub fn parse_bool(v: &str) -> Option<bool> {
    match v.trim() {
        "true" => Some(true),
        "false" => Some(false),
        _ => None,
    }
}

/// Le nombre d'une valeur GVariant, son type devant (`uint32 30`) ou non.
pub fn parse_int(v: &str) -> Option<i64> {
    v.split_whitespace().last()?.parse().ok()
}

/// Le nombre à virgule d'une valeur GVariant (`1.0`, `1.25`).
pub fn parse_float(v: &str) -> Option<f64> {
    v.split_whitespace().last()?.parse().ok()
}

/// Deux valeurs GVariant égales : textes identiques, ou mêmes nombres
/// (`1.0` et `1.00`, `uint32 30` et `30`).
pub fn same(a: &str, b: &str) -> bool {
    a.trim() == b.trim()
        || matches!((parse_float(a), parse_float(b)), (Some(x), Some(y)) if (x - y).abs() < 1e-6)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn valeurs() {
        assert_eq!(parse_bool("true\n"), Some(true));
        assert_eq!(parse_bool("'x'"), None);
        assert_eq!(parse_int("uint32 30"), Some(30));
        assert_eq!(parse_int("-1"), Some(-1));
        assert!(same("1.0", "1.00"));
        assert!(same("uint32 30", "30"));
        assert!(!same("true", "false"));
        assert!(!same("1.25", "1.0"));
    }
}
