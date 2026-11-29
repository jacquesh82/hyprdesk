//! Portail Account servi par le socle `hyprdesk-portal` (FDO.29, MLG-426) :
//! `GetUserInformation` ouvre la carte de [`crate::portal_compte_carte`]
//! (nom, avatar, raison donnée par l'application ; « Partager » ou
//! « Refuser »), avec la propriété `version`. La logique pure est dans
//! [`crate::portal_compte`], la lecture du compte dans [`crate::compte`].

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};

use zbus::object_server::ObjectServer;
use zbus::zvariant::{OwnedObjectPath, OwnedValue};

use crate::compte::Compte;
use crate::portal_compte as pc;
use crate::portal_socle::{abandon, demandeur, fermeture, publier_request, retirer_request};

/// La réponse de la carte sans la montrer (les tests).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SansCarte {
    /// « Partager ».
    Partager,
    /// « Refuser ».
    Refuser,
    /// Attend l'abandon de la demande (`Request.Close`, départ).
    Attendre,
}

/// L'implémentation du portail Account servie par le socle.
#[derive(Default)]
pub struct Comptes {
    /// `None` : la carte, en vraie fenêtre (le socle).
    pub sans_carte: Option<SansCarte>,
    /// Le compte montré à la place de celui de l'utilisateur (les tests :
    /// aucune donnée du poste ne sort d'un essai).
    pub compte: Option<Compte>,
    n: AtomicU64,
}

impl Comptes {
    /// Une instance qui répond sans carte, pour ce compte (les tests).
    pub fn essai(s: SansCarte, compte: Compte) -> Self {
        Comptes {
            sans_carte: Some(s),
            compte: Some(compte),
            ..Default::default()
        }
    }
}

#[zbus::interface(name = "org.freedesktop.impl.portal.Account")]
impl Comptes {
    /// La version de l'interface, sous le nom de la spec
    /// ([`crate::portal_socle::VERSIONS`]).
    #[zbus(property, name = "version")]
    fn version(&self) -> u32 {
        crate::portal_socle::version_de(pc::ACCOUNT)
    }

    /// Une application demande le nom et l'avatar de l'utilisateur : la
    /// carte, réponse 0 (partagés : `id`, `name`, `image`), 1 (refusé) ou 2
    /// (abandonné, compte illisible).
    async fn get_user_information(
        &self,
        handle: OwnedObjectPath,
        app_id: String,
        window: String,
        options: HashMap<String, OwnedValue>,
        #[zbus(connection)] conn: &zbus::Connection,
        #[zbus(object_server)] server: &ObjectServer,
    ) -> (u32, HashMap<String, OwnedValue>) {
        let n = self.n.fetch_add(1, Ordering::Relaxed) + 1;
        let raison = pc::raison(&options);
        let compte = match &self.compte {
            Some(c) => Some(c.clone()),
            None => crate::compte::courant().await,
        };
        let Some(compte) = compte else {
            tracing::warn!("portail compte : demande {n} de {app_id} : compte illisible (passwd)");
            return (pc::AUTRE, HashMap::new());
        };
        tracing::info!(
            "portail compte : demande {n} de {app_id} (parent {window}) : {}",
            pc::résumé(raison.as_deref(), &compte)
        );
        // L'objet Request au handle : `Close` de l'application, ou son
        // départ du bus, ferme la carte (réponse « autre »).
        let fermer = match publier_request(server, &handle.as_ref()).await {
            Ok(f) => f,
            Err(e) => {
                tracing::warn!("portail compte : objet Request {handle} : {e}");
                return (pc::AUTRE, HashMap::new());
            }
        };
        let fini = fermeture(abandon(conn, &handle.as_ref(), fermer));
        let décision = match self.sans_carte {
            Some(SansCarte::Partager) => Some(true),
            Some(SansCarte::Refuser) => Some(false),
            Some(SansCarte::Attendre) => {
                fini.await;
                None
            }
            None => {
                let apps = crate::launch::installed_apps();
                let app = crate::portal_access::nom_de_l_application(&app_id, &apps);
                let qui = demandeur(conn, handle.as_str(), &app_id, &window).await;
                crate::portal_compte_carte::demander(
                    crate::portal_compte_carte::Entrée {
                        app,
                        raison: raison.clone(),
                        compte: compte.clone(),
                        qui,
                    },
                    fini,
                )
                .await
            }
        };
        retirer_request(server, &handle.as_ref()).await;
        match décision {
            Some(true) => {
                tracing::info!("portail compte : demande {n} : partagé");
                (pc::PARTAGÉ, pc::résultats(&compte))
            }
            Some(false) => {
                tracing::info!("portail compte : demande {n} : refusé");
                (pc::REFUSÉ, HashMap::new())
            }
            None => {
                tracing::info!("portail compte : demande {n} abandonnée");
                (pc::AUTRE, HashMap::new())
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::compte::Source;
    use std::path::PathBuf;
    use zbus::zvariant::{ObjectPath, Value};

    /// Un compte factice : aucune donnée du poste dans un essai.
    fn factice(avatar: Option<PathBuf>) -> Compte {
        Compte {
            uid: 1000,
            identifiant: "user".into(),
            nom: "Camille Martin".into(),
            source_nom: Source::Passwd,
            source_avatar: avatar.as_ref().map(|_| Source::Face),
            avatar,
        }
    }

    async fn poser(conn: &zbus::Connection, s: SansCarte, c: Compte) {
        let serveur = conn.object_server();
        let _ = serveur
            .remove::<Comptes, _>(crate::portal_socle::OBJECT_PATH)
            .await;
        serveur
            .at(crate::portal_socle::OBJECT_PATH, Comptes::essai(s, c))
            .await
            .unwrap();
    }

    /// Le portail Account sur le bus (MLG-426), sans carte : propriété
    /// `version` ; `GetUserInformation` partagé (`id`, `name`, `image` en
    /// `file://`), sans avatar (pas d'`image`), refusé (1), abandonné par
    /// `Request.Close` (2) ; l'objet `Request` retiré après chaque réponse.
    #[tokio::test(flavor = "multi_thread")]
    #[ignore = "exécuter sous dbus-run-session, jamais sur le bus de la session utilisateur"]
    async fn compte_sur_le_bus() {
        let conn = zbus::Connection::session().await.unwrap();
        let dest = conn.unique_name().unwrap().to_string();
        let chemin = crate::portal_socle::OBJECT_PATH;
        poser(
            &conn,
            SansCarte::Partager,
            factice(Some("/home/user/.face".into())),
        )
        .await;
        let p = zbus::fdo::PropertiesProxy::builder(&conn)
            .destination(dest.clone())
            .unwrap()
            .path(chemin)
            .unwrap()
            .build()
            .await
            .unwrap();
        let v = p
            .get(
                zbus::names::InterfaceName::try_from(pc::ACCOUNT).unwrap(),
                "version",
            )
            .await
            .unwrap();
        assert_eq!(u32::try_from(v).unwrap(), 1);
        let appel = |jeton: &'static str, raison: Option<&'static str>| {
            let conn = conn.clone();
            let dest = dest.clone();
            async move {
                let handle = ObjectPath::try_from(format!(
                    "/org/freedesktop/portal/desktop/request/org_example/{jeton}"
                ))
                .unwrap();
                let mut options: HashMap<String, OwnedValue> = HashMap::new();
                if let Some(r) = raison {
                    options.insert(
                        "reason".into(),
                        OwnedValue::try_from(Value::from(r)).unwrap(),
                    );
                }
                let r: (u32, HashMap<String, OwnedValue>) = conn
                    .call_method(
                        Some(dest.as_str()),
                        chemin,
                        Some(pc::ACCOUNT),
                        "GetUserInformation",
                        &(handle.clone(), "org.exemple.Recettes", "", options),
                    )
                    .await
                    .unwrap()
                    .body()
                    .deserialize()
                    .unwrap();
                // L'objet Request ne reste pas servi après la réponse.
                let close = conn
                    .call_method(
                        Some(dest.as_str()),
                        handle,
                        Some("org.freedesktop.impl.portal.Request"),
                        "Close",
                        &(),
                    )
                    .await;
                assert!(close.is_err());
                r
            }
        };
        let texte =
            |r: &HashMap<String, OwnedValue>, k: &str| <&str>::try_from(&r[k]).unwrap().to_string();
        // Partagé : identifiant, nom, avatar en adresse.
        let (réponse, r) = appel("c1", Some("Pour signer vos recettes.")).await;
        assert_eq!(réponse, pc::PARTAGÉ);
        assert_eq!(texte(&r, "id"), "user");
        assert_eq!(texte(&r, "name"), "Camille Martin");
        assert_eq!(texte(&r, "image"), "file:///home/user/.face");
        // Sans avatar : pas d'`image`.
        poser(&conn, SansCarte::Partager, factice(None)).await;
        let (réponse, r) = appel("c2", None).await;
        assert_eq!(réponse, pc::PARTAGÉ);
        assert_eq!(r.len(), 2);
        assert!(!r.contains_key("image"));
        // Refusé : 1, rien de partagé.
        poser(&conn, SansCarte::Refuser, factice(None)).await;
        let (réponse, r) = appel("c3", None).await;
        assert_eq!(réponse, pc::REFUSÉ);
        assert!(r.is_empty());
        // Abandonné par `Request.Close` : 2.
        poser(&conn, SansCarte::Attendre, factice(None)).await;
        let handle = ObjectPath::try_from(
            "/org/freedesktop/portal/desktop/request/org_example/c4".to_string(),
        )
        .unwrap();
        let attente = {
            let conn = conn.clone();
            let dest = dest.clone();
            let handle = handle.clone();
            tokio::spawn(async move {
                let r: (u32, HashMap<String, OwnedValue>) = conn
                    .call_method(
                        Some(dest.as_str()),
                        chemin,
                        Some(pc::ACCOUNT),
                        "GetUserInformation",
                        &(
                            handle,
                            "org.exemple.Recettes",
                            "",
                            HashMap::<String, OwnedValue>::new(),
                        ),
                    )
                    .await
                    .unwrap()
                    .body()
                    .deserialize()
                    .unwrap();
                r
            })
        };
        let mut fermé = false;
        for _ in 0..50 {
            tokio::time::sleep(std::time::Duration::from_millis(20)).await;
            if conn
                .call_method(
                    Some(dest.as_str()),
                    handle.clone(),
                    Some("org.freedesktop.impl.portal.Request"),
                    "Close",
                    &(),
                )
                .await
                .is_ok()
            {
                fermé = true;
                break;
            }
        }
        assert!(fermé);
        let (réponse, r) = attente.await.unwrap();
        assert_eq!(réponse, pc::AUTRE);
        assert!(r.is_empty());
    }

    /// Essai manuel du parcours entier avec le vrai frontend
    /// (`/usr/lib/xdg-desktop-portal`, 1.22), sous `dbus-run-session` avec
    /// un bus sans activation et un `XDG_RUNTIME_DIR` à part (dossier
    /// d'essai `HYPRDESK_ESSAI_DONNEES`) : le socle d'essai tient le nom de
    /// hyprdesk et partage un compte factice dont l'avatar est un PNG du
    /// dossier d'essai ; `org.freedesktop.portal.Account.GetUserInformation`
    /// rend `id`, `name` et `image` à l'appelant hôte (la raison passée), sa
    /// `version` est lue ; puis un refus rend 1. Le frontend est arrêté par
    /// son PID.
    #[tokio::test(flavor = "multi_thread")]
    #[ignore = "essai manuel : vrai frontend, bus privé sans activation, dossiers à part"]
    async fn compte_par_le_frontend() {
        use iced::futures::StreamExt;
        let Some(données) =
            std::env::var_os("HYPRDESK_ESSAI_DONNEES").map(std::path::PathBuf::from)
        else {
            panic!("HYPRDESK_ESSAI_DONNEES : un dossier d'essai à part");
        };
        let racine = données.join("essai-compte");
        let _ = std::fs::remove_dir_all(&racine);
        let (data, config, portails) = (
            racine.join("data"),
            racine.join("config"),
            racine.join("portals"),
        );
        std::fs::create_dir_all(&data).unwrap();
        std::fs::create_dir_all(config.join("xdg-desktop-portal")).unwrap();
        std::fs::create_dir_all(&portails).unwrap();
        let avatar = racine.join("avatar.png");
        std::fs::write(&avatar, b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR").unwrap();
        std::fs::write(
            portails.join("hyprdesk.portal"),
            crate::filechooser::portal_file(),
        )
        .unwrap();
        std::fs::write(
            config.join("xdg-desktop-portal/hyprdesk-portals.conf"),
            format!("[preferred]\ndefault=none\n{}=hyprdesk\n", pc::ACCOUNT),
        )
        .unwrap();
        let socle = zbus::Connection::session().await.unwrap();
        socle
            .object_server()
            .at(
                crate::portal_socle::OBJECT_PATH,
                Comptes::essai(SansCarte::Partager, factice(Some(avatar.clone()))),
            )
            .await
            .unwrap();
        crate::portal_socle::prendre_le_nom(&socle).await.unwrap();
        let mut frontend = std::process::Command::new("/usr/lib/xdg-desktop-portal")
            .arg("--replace")
            .env("XDG_DATA_HOME", &data)
            .env("XDG_CONFIG_HOME", &config)
            .env("XDG_DESKTOP_PORTAL_DIR", &portails)
            .env("XDG_CURRENT_DESKTOP", "hyprdesk")
            .env_remove("WAYLAND_DISPLAY")
            .env_remove("DISPLAY")
            .stdout(std::process::Stdio::null())
            .stderr(std::fs::File::create(racine.join("frontend.log")).unwrap())
            .spawn()
            .unwrap();
        let pid = frontend.id();
        let résultat = async {
            let app = zbus::Connection::session().await.unwrap();
            let dbus = zbus::fdo::DBusProxy::new(&app).await.unwrap();
            let mut prêt = false;
            for _ in 0..100 {
                if dbus
                    .name_has_owner("org.freedesktop.portal.Desktop".try_into().unwrap())
                    .await
                    .unwrap_or(false)
                {
                    prêt = true;
                    break;
                }
                tokio::time::sleep(std::time::Duration::from_millis(100)).await;
            }
            assert!(prêt, "frontend absent du bus");
            let version: u32 = zbus::fdo::PropertiesProxy::builder(&app)
                .destination("org.freedesktop.portal.Desktop")
                .unwrap()
                .path("/org/freedesktop/portal/desktop")
                .unwrap()
                .build()
                .await
                .unwrap()
                .get(
                    zbus::names::InterfaceName::try_from("org.freedesktop.portal.Account").unwrap(),
                    "version",
                )
                .await
                .unwrap()
                .try_into()
                .unwrap();
            eprintln!("version du frontend : {version}");
            let envoyeur = app
                .unique_name()
                .unwrap()
                .trim_start_matches(':')
                .replace('.', "_");
            let demander = |jeton: &'static str| {
                let app = app.clone();
                let envoyeur = envoyeur.clone();
                async move {
                    let chemin =
                        format!("/org/freedesktop/portal/desktop/request/{envoyeur}/{jeton}");
                    let règle = zbus::MatchRule::builder()
                        .msg_type(zbus::message::Type::Signal)
                        .interface("org.freedesktop.portal.Request")
                        .unwrap()
                        .member("Response")
                        .unwrap()
                        .path(chemin.clone())
                        .unwrap()
                        .build();
                    let mut réponses = zbus::MessageStream::for_match_rule(règle, &app, None)
                        .await
                        .unwrap();
                    let mut opts: HashMap<&str, Value> = HashMap::new();
                    opts.insert("handle_token", Value::from(jeton));
                    opts.insert("reason", Value::from("Pour signer vos recettes."));
                    let handle: OwnedObjectPath = app
                        .call_method(
                            Some("org.freedesktop.portal.Desktop"),
                            "/org/freedesktop/portal/desktop",
                            Some("org.freedesktop.portal.Account"),
                            "GetUserInformation",
                            &("", opts),
                        )
                        .await
                        .unwrap()
                        .body()
                        .deserialize()
                        .unwrap();
                    assert_eq!(handle.as_str(), chemin);
                    let m =
                        tokio::time::timeout(std::time::Duration::from_secs(10), réponses.next())
                            .await
                            .expect("pas de réponse")
                            .unwrap()
                            .unwrap();
                    let r: (u32, HashMap<String, OwnedValue>) = m.body().deserialize().unwrap();
                    r
                }
            };
            let (code, r) = demander("compte1").await;
            assert_eq!(code, 0, "{r:?}");
            assert_eq!(<&str>::try_from(&r["id"]).unwrap(), "user");
            assert_eq!(<&str>::try_from(&r["name"]).unwrap(), "Camille Martin");
            assert_eq!(
                <&str>::try_from(&r["image"]).unwrap(),
                crate::filechooser::file_uri(&avatar)
            );
            socle
                .object_server()
                .remove::<Comptes, _>(crate::portal_socle::OBJECT_PATH)
                .await
                .unwrap();
            socle
                .object_server()
                .at(
                    crate::portal_socle::OBJECT_PATH,
                    Comptes::essai(SansCarte::Refuser, factice(None)),
                )
                .await
                .unwrap();
            let (code, r) = demander("compte2").await;
            assert_eq!(code, 1, "{r:?}");
            assert!(r.is_empty());
        };
        let fin = tokio::time::timeout(std::time::Duration::from_secs(30), résultat).await;
        // Le frontend arrêté par son PID, quoi qu'il arrive.
        let _ = std::process::Command::new("kill")
            .arg(pid.to_string())
            .status();
        let _ = frontend.wait();
        fin.expect("essai trop long");
    }
}
