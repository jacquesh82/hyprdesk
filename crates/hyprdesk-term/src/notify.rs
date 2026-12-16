//! Notifications du bureau (`org.freedesktop.Notifications`) : fin d'une
//! commande, messages des plugins. Un clic ramène au terminal.

/// Attente d'un clic ; au-delà, la notification reste mais ne ramène plus.
#[cfg(unix)]
const WAIT: std::time::Duration = std::time::Duration::from_secs(600);

/// Montre une notification ; `true` si l'utilisateur a cliqué dessus.
#[cfg(unix)]
pub async fn show(title: String, body: String) -> bool {
    match tokio::time::timeout(WAIT, clicked(title, body)).await {
        Ok(Ok(c)) => c,
        Ok(Err(e)) => {
            log::warn!("notification : {e}");
            false
        }
        Err(_) => false,
    }
}

#[cfg(windows)]
pub async fn show(_: String, _: String) -> bool {
    false
}

#[cfg(unix)]
async fn clicked(title: String, body: String) -> zbus::Result<bool> {
    use iced::futures::StreamExt;
    use std::collections::HashMap;
    use zbus::zvariant::Value;

    let bus = zbus::Connection::session().await?;
    let proxy = zbus::Proxy::new(
        &bus,
        "org.freedesktop.Notifications",
        "/org/freedesktop/Notifications",
        "org.freedesktop.Notifications",
    )
    .await?;
    let mut signals = proxy.receive_all_signals().await?;
    let hints: HashMap<&str, Value<'_>> =
        HashMap::from([("desktop-entry", Value::from(crate::app::APP_ID))]);
    // Le corps peut porter du balisage : ce qui vient d'un programme est
    // montré tel quel.
    let id: u32 = proxy
        .call(
            "Notify",
            &(
                "HyprTerm",
                0u32,
                crate::app::APP_ID,
                title.as_str(),
                escape(&body).as_str(),
                ["default", hyprdesk_i18n::tr("Afficher")].as_slice(),
                hints,
                -1i32,
            ),
        )
        .await?;
    while let Some(s) = signals.next().await {
        let header = s.header();
        match header.member().map(|m| m.as_str()) {
            Some("ActionInvoked") => {
                let (n, _): (u32, String) = s.body().deserialize()?;
                if n == id {
                    return Ok(true);
                }
            }
            Some("NotificationClosed") => {
                let (n, _): (u32, u32) = s.body().deserialize()?;
                if n == id {
                    return Ok(false);
                }
            }
            _ => {}
        }
    }
    Ok(false)
}

#[cfg(any(unix, test))]
fn escape(s: &str) -> String {
    let s: String = s
        .chars()
        .filter(|c| !c.is_control() || *c == '\n')
        .take(500)
        .collect();
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

#[cfg(test)]
mod tests {
    #[test]
    fn balisage_neutralise() {
        assert_eq!(
            super::escape("a <b>&\x1b[0m\nc"),
            "a &lt;b&gt;&amp;[0m\nc"
        );
    }
}
