//! Magasin de permissions des portails (`xdg-permission-store`,
//! `org.freedesktop.impl.portal.PermissionStore`) : ce que les applications
//! ont reçu par le portail Access — caméra, micro, position —, lu pour
//! Réglages → Applications (FDO.8, MLG-388) et retirable une à une. Le
//! frontend (`xdg-desktop-portal`) y écrit la réponse de la carte de
//! permission ; hyprdesk lit et retire, et n'écrit que dans sa propre
//! table, celle des périphériques USB retenus (MLG-433).

use std::collections::HashMap;

use zbus::zvariant::OwnedValue;

/// Le magasin sur le bus de session (activé par D-Bus avec le portail).
pub const NOM: &str = "org.freedesktop.impl.portal.PermissionStore";
pub const CHEMIN: &str = "/org/freedesktop/impl/portal/PermissionStore";
pub const INTERFACE: &str = "org.freedesktop.impl.portal.PermissionStore";

/// Les entrées suivies : table, identifiant, libellé (clé de traduction).
/// Celles qu'écrit xdg-desktop-portal 1.22 pour la caméra, la position, la
/// capture d'écran et le travail en arrière-plan ; le micro dans la même
/// table que la caméra (ancien portail Device).
pub const SUIVIES: [(&str, &str, &str); 5] = [
    ("devices", "camera", "Caméra"),
    ("devices", "microphone", "Micro"),
    ("location", "location", "Localisation"),
    ("screenshot", "screenshot", "Capture d'écran"),
    ("background", "background", "Arrière-plan"),
];

/// Une permission d'une application.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Permission {
    pub table: String,
    pub id: String,
    /// L'identifiant de l'application (vide : les applications hôtes sans
    /// identifiant).
    pub app: String,
    pub valeurs: Vec<String>,
}

/// Ce que dit une permission.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum État {
    Accordée,
    /// Accordée avec une précision (la position : `EXACT`, `CITY`…).
    AccordéeÀ(String),
    Refusée,
    /// Une valeur que hyprdesk ne connaît pas, dite telle quelle.
    Autre(String),
}

/// L'état d'une permission d'après ses valeurs : `yes` / `no` pour les
/// appareils ; le niveau de précision puis l'heure pour la position (`NONE`
/// refusée).
pub fn état(p: &Permission) -> État {
    let v = p.valeurs.first().map(|s| s.trim()).unwrap_or("");
    match (p.table.as_str(), v) {
        (_, "yes") => État::Accordée,
        (_, "no") => État::Refusée,
        ("location", "NONE") => État::Refusée,
        ("location", niveau)
            if ["COUNTRY", "CITY", "NEIGHBORHOOD", "STREET", "EXACT"].contains(&niveau) =>
        {
            État::AccordéeÀ(niveau.to_string())
        }
        (_, autre) => État::Autre(autre.to_string()),
    }
}

/// Le texte d'un état (clés de traduction).
pub fn texte_état(e: &État) -> String {
    use crate::i18n::tr;
    match e {
        État::Accordée => tr("accordée").to_string(),
        État::AccordéeÀ(n) => {
            let précision = match n.as_str() {
                "COUNTRY" => tr("au pays"),
                "CITY" => tr("à la ville"),
                "NEIGHBORHOOD" => tr("au quartier"),
                "STREET" => tr("à la rue"),
                _ => tr("exacte"),
            };
            crate::tr!("accordée, précision {p}", p = précision).to_string()
        }
        État::Refusée => tr("refusée").to_string(),
        État::Autre(v) if v.is_empty() => tr("sans valeur").to_string(),
        État::Autre(v) => crate::tr!("valeur « {v} »", v = v.clone()).to_string(),
    }
}

/// Le libellé d'une permission : celui de son entrée suivie, le nom rangé
/// d'un périphérique USB retenu (MLG-433), sinon table et identifiant.
pub fn libellé_de(p: &Permission) -> String {
    if p.table == crate::portal_usb::TABLE_RETENUE {
        return crate::portal_usb::libellé_retenu(&p.id, &p.valeurs);
    }
    libellé(&p.table, &p.id)
}

/// Le libellé d'une entrée suivie (clé de traduction), l'identifiant sinon.
pub fn libellé(table: &str, id: &str) -> String {
    SUIVIES
        .iter()
        .find(|(t, i, _)| *t == table && *i == id)
        .map(|(_, _, l)| crate::i18n::tr(l).to_string())
        .unwrap_or_else(|| format!("{table}/{id}"))
}

/// Les permissions d'une entrée (`Lookup` : application → valeurs), triées
/// par application.
pub fn permissions_de(
    table: &str,
    id: &str,
    par_app: HashMap<String, Vec<String>>,
) -> Vec<Permission> {
    let mut v: Vec<Permission> = par_app
        .into_iter()
        .map(|(app, valeurs)| Permission {
            table: table.to_string(),
            id: id.to_string(),
            app,
            valeurs,
        })
        .collect();
    v.sort_by(|a, b| a.app.cmp(&b.app));
    v
}

/// Une entrée absente du magasin : rien d'accordé, pas une erreur.
fn absente(e: &zbus::Error) -> bool {
    matches!(e, zbus::Error::MethodError(nom, _, _) if nom.as_str() == "org.freedesktop.portal.Error.NotFound")
}

/// Les permissions suivies, lues du magasin `dest` (le nom du magasin, ou
/// une connexion d'essai). Une entrée absente ne compte pas ; un magasin
/// injoignable est une erreur dite.
pub async fn lire_sur(conn: &zbus::Connection, dest: &str) -> Result<Vec<Permission>, String> {
    let mut out = Vec::new();
    for (table, id, _) in SUIVIES {
        let r = conn
            .call_method(Some(dest), CHEMIN, Some(INTERFACE), "Lookup", &(table, id))
            .await;
        match r {
            Ok(m) => {
                let (par_app, _données): (HashMap<String, Vec<String>>, OwnedValue) =
                    m.body().deserialize().map_err(|e| e.to_string())?;
                out.extend(permissions_de(table, id, par_app));
            }
            Err(e) if absente(&e) => {}
            Err(e) => {
                return Err(
                    crate::tr!("magasin de permissions injoignable : {e}", e = e).to_string(),
                );
            }
        }
    }
    // Les périphériques USB retenus par hyprdesk (MLG-433) : une entrée par
    // périphérique, listée (`List`) puis lue.
    let table = crate::portal_usb::TABLE_RETENUE;
    let ids: Vec<String> = match conn
        .call_method(Some(dest), CHEMIN, Some(INTERFACE), "List", &(table,))
        .await
    {
        Ok(m) => m.body().deserialize().map_err(|e| e.to_string())?,
        Err(e) if absente(&e) => Vec::new(),
        Err(e) => {
            return Err(crate::tr!("magasin de permissions injoignable : {e}", e = e).to_string());
        }
    };
    let mut ids = ids;
    ids.sort();
    for id in ids {
        match conn
            .call_method(Some(dest), CHEMIN, Some(INTERFACE), "Lookup", &(table, &id))
            .await
        {
            Ok(m) => {
                let (par_app, _données): (HashMap<String, Vec<String>>, OwnedValue) =
                    m.body().deserialize().map_err(|e| e.to_string())?;
                out.extend(permissions_de(table, &id, par_app));
            }
            Err(e) if absente(&e) => {}
            Err(e) => {
                return Err(
                    crate::tr!("magasin de permissions injoignable : {e}", e = e).to_string(),
                );
            }
        }
    }
    Ok(out)
}

/// Les valeurs rangées pour `app` dans l'entrée `table`/`id` du magasin
/// `dest` : `None` si rien n'est rangé (entrée ou application absente). Le
/// portail Screenshot (MLG-427) y lit l'accord de capture quand le frontend
/// ne l'a pas fait ; hyprdesk n'y écrit pas.
pub async fn valeurs_sur(
    conn: &zbus::Connection,
    dest: &str,
    table: &str,
    id: &str,
    app: &str,
) -> Result<Option<Vec<String>>, String> {
    match conn
        .call_method(Some(dest), CHEMIN, Some(INTERFACE), "Lookup", &(table, id))
        .await
    {
        Ok(m) => {
            let (mut par_app, _données): (HashMap<String, Vec<String>>, OwnedValue) =
                m.body().deserialize().map_err(|e| e.to_string())?;
            Ok(par_app.remove(app))
        }
        Err(e) if absente(&e) => Ok(None),
        Err(e) => Err(crate::tr!("magasin de permissions injoignable : {e}", e = e).to_string()),
    }
}

/// Range `valeurs` pour `app` dans l'entrée `table`/`id` du magasin `dest`
/// (`SetPermission`, l'entrée créée au besoin). Seul le portail Usb s'en
/// sert (MLG-433), pour sa propre table, après « Se souvenir de ce choix ».
pub async fn ranger_sur(
    conn: &zbus::Connection,
    dest: &str,
    table: &str,
    id: &str,
    app: &str,
    valeurs: &[String],
) -> Result<(), String> {
    conn.call_method(
        Some(dest),
        CHEMIN,
        Some(INTERFACE),
        "SetPermission",
        &(table, true, id, app, valeurs),
    )
    .await
    .map(|_| ())
    .map_err(|e| e.to_string())
}

/// Les permissions suivies du magasin de la session.
pub async fn lire() -> Result<Vec<Permission>, String> {
    let conn = zbus::Connection::session()
        .await
        .map_err(|e| e.to_string())?;
    lire_sur(&conn, NOM).await
}

/// Retire la permission de `p.app` (`DeletePermission`) : l'application
/// redemandera, par la carte de permission.
pub async fn retirer_sur(
    conn: &zbus::Connection,
    dest: &str,
    p: &Permission,
) -> Result<(), String> {
    conn.call_method(
        Some(dest),
        CHEMIN,
        Some(INTERFACE),
        "DeletePermission",
        &(p.table.as_str(), p.id.as_str(), p.app.as_str()),
    )
    .await
    .map(|_| ())
    .map_err(|e| e.to_string())
}

/// [`retirer_sur`] pour le magasin de la session.
pub async fn retirer(p: &Permission) -> Result<(), String> {
    let conn = zbus::Connection::session()
        .await
        .map_err(|e| e.to_string())?;
    retirer_sur(&conn, NOM, p).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    fn p(table: &str, valeurs: &[&str]) -> Permission {
        Permission {
            table: table.into(),
            id: "x".into(),
            app: "org.exemple.app".into(),
            valeurs: valeurs.iter().map(|s| s.to_string()).collect(),
        }
    }

    #[test]
    fn états() {
        assert_eq!(état(&p("devices", &["yes"])), État::Accordée);
        assert_eq!(état(&p("devices", &["no"])), État::Refusée);
        assert_eq!(état(&p("location", &["NONE", "0"])), État::Refusée);
        assert_eq!(
            état(&p("location", &["CITY", "1700000000"])),
            État::AccordéeÀ("CITY".into())
        );
        assert_eq!(
            état(&p("devices", &["peut-être"])),
            État::Autre("peut-être".into())
        );
        assert_eq!(état(&p("devices", &[])), État::Autre(String::new()));
        assert!(texte_état(&État::AccordéeÀ("CITY".into())).contains("ville"));
        assert_eq!(texte_état(&État::Refusée), "refusée");
    }

    #[test]
    fn libellés_et_tri() {
        assert_eq!(libellé("devices", "camera"), "Caméra");
        assert_eq!(libellé("location", "location"), "Localisation");
        assert_eq!(libellé("screenshot", "screenshot"), "Capture d'écran");
        assert_eq!(libellé("gamemode", "gamemode"), "gamemode/gamemode");
        let mut m = HashMap::new();
        m.insert("org.b".to_string(), vec!["yes".to_string()]);
        m.insert("org.a".to_string(), vec!["no".to_string()]);
        let v = permissions_de("devices", "camera", m);
        assert_eq!(
            v.iter().map(|p| p.app.as_str()).collect::<Vec<_>>(),
            ["org.a", "org.b"]
        );
        assert!(v.iter().all(|p| p.table == "devices" && p.id == "camera"));
    }

    /// Une entrée du magasin : application → valeurs.
    type ParApp = HashMap<String, Vec<String>>;

    /// Les erreurs du faux magasin, sous le nom de celles du vrai.
    #[derive(Debug, zbus::DBusError)]
    #[zbus(prefix = "org.freedesktop.portal.Error")]
    enum ErreurMagasin {
        #[zbus(error)]
        ZBus(zbus::Error),
        NotFound(String),
        Failed(String),
    }

    /// Un faux magasin : la caméra accordée à une application et refusée à
    /// une autre, la position accordée, le micro absent (`NotFound`) ;
    /// `DeletePermission` retire. `panne` : il répond `Failed`.
    struct FauxMagasin {
        panne: bool,
        tables: Mutex<HashMap<(String, String), ParApp>>,
    }

    #[zbus::interface(name = "org.freedesktop.impl.portal.PermissionStore")]
    impl FauxMagasin {
        fn lookup(
            &self,
            table: String,
            id: String,
        ) -> Result<(HashMap<String, Vec<String>>, OwnedValue), ErreurMagasin> {
            if self.panne {
                return Err(ErreurMagasin::Failed("panne".into()));
            }
            let t = self.tables.lock().unwrap();
            match t.get(&(table, id)) {
                Some(m) => Ok((m.clone(), OwnedValue::from(0u32))),
                None => Err(ErreurMagasin::NotFound("absente".into())),
            }
        }

        fn list(&self, table: String) -> Result<Vec<String>, ErreurMagasin> {
            if self.panne {
                return Err(ErreurMagasin::Failed("panne".into()));
            }
            Ok(self
                .tables
                .lock()
                .unwrap()
                .keys()
                .filter(|(t, _)| *t == table)
                .map(|(_, id)| id.clone())
                .collect())
        }

        fn set_permission(
            &self,
            table: String,
            _create: bool,
            id: String,
            app: String,
            permissions: Vec<String>,
        ) {
            self.tables
                .lock()
                .unwrap()
                .entry((table, id))
                .or_default()
                .insert(app, permissions);
        }

        fn delete_permission(&self, table: String, id: String, app: String) {
            if let Some(m) = self.tables.lock().unwrap().get_mut(&(table, id)) {
                m.remove(&app);
            }
        }
    }

    /// Le magasin sur le bus (sous dbus-run-session) : lu, une permission
    /// retirée, relu ; une entrée qui manque ne compte pas, un magasin
    /// absent est une erreur.
    #[tokio::test(flavor = "multi_thread")]
    #[ignore = "exécuter sous dbus-run-session, jamais sur le bus de la session utilisateur"]
    async fn magasin_sur_le_bus() {
        let conn = zbus::Connection::session().await.unwrap();
        let mut tables = HashMap::new();
        let vec = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        tables.insert(
            ("devices".to_string(), "camera".to_string()),
            HashMap::from([
                ("org.exemple.Un".to_string(), vec(&["yes"])),
                ("org.exemple.Deux".to_string(), vec(&["no"])),
            ]),
        );
        tables.insert(
            ("location".to_string(), "location".to_string()),
            HashMap::from([("org.exemple.Un".to_string(), vec(&["EXACT", "1700000000"]))]),
        );
        conn.object_server()
            .at(
                CHEMIN,
                FauxMagasin {
                    panne: false,
                    tables: Mutex::new(tables),
                },
            )
            .await
            .unwrap();
        let dest = conn.unique_name().unwrap().to_string();
        // Le micro absent (`NotFound`) ne compte pas.
        let v = lire_sur(&conn, &dest).await.unwrap();
        assert_eq!(
            v.iter()
                .map(|p| (p.id.as_str(), p.app.as_str(), état(p)))
                .collect::<Vec<_>>(),
            vec![
                ("camera", "org.exemple.Deux", État::Refusée),
                ("camera", "org.exemple.Un", État::Accordée),
                (
                    "location",
                    "org.exemple.Un",
                    État::AccordéeÀ("EXACT".into())
                ),
            ]
        );
        // Une application seule (portail Screenshot, MLG-427) : rangée,
        // absente de l'entrée, entrée absente.
        assert_eq!(
            valeurs_sur(&conn, &dest, "devices", "camera", "org.exemple.Deux")
                .await
                .unwrap(),
            Some(vec(&["no"]))
        );
        assert_eq!(
            valeurs_sur(&conn, &dest, "devices", "camera", "org.exemple.Trois")
                .await
                .unwrap(),
            None
        );
        assert_eq!(
            valeurs_sur(&conn, &dest, "screenshot", "screenshot", "org.exemple.Un")
                .await
                .unwrap(),
            None
        );
        // Un périphérique USB retenu par hyprdesk (MLG-433) : rangé, listé
        // à la suite avec son nom, retiré.
        let usb = crate::portal_usb::TABLE_RETENUE;
        ranger_sur(
            &conn,
            &dest,
            usb,
            "usb:1209/0001/S1",
            "org.exemple.Un",
            &vec(&["yes", "rw", "Carte d'essai"]),
        )
        .await
        .unwrap();
        let w = lire_sur(&conn, &dest).await.unwrap();
        assert_eq!(w.len(), 4);
        let u = &w[3];
        assert_eq!((u.table.as_str(), u.id.as_str()), (usb, "usb:1209/0001/S1"));
        assert_eq!(état(u), État::Accordée);
        assert_eq!(libellé_de(u), "USB, Carte d'essai (lecture et écriture)");
        retirer_sur(&conn, &dest, u).await.unwrap();
        assert_eq!(lire_sur(&conn, &dest).await.unwrap().len(), 3);
        retirer_sur(&conn, &dest, &v[1]).await.unwrap();
        let v = lire_sur(&conn, &dest).await.unwrap();
        assert_eq!(v.len(), 2);
        assert!(
            !v.iter()
                .any(|p| p.id == "camera" && p.app == "org.exemple.Un")
        );
        // Un magasin qui répond autre chose que `NotFound` : erreur dite.
        conn.object_server()
            .interface::<_, FauxMagasin>(CHEMIN)
            .await
            .unwrap()
            .get_mut()
            .await
            .panne = true;
        assert!(lire_sur(&conn, &dest).await.is_err());
        // Personne au nom : erreur dite.
        assert!(lire_sur(&conn, "org.exemple.MagasinAbsent").await.is_err());
    }
}
