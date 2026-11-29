use crate::backend::{self, Password};
use std::{collections::HashMap, time::Duration};
use tokio::process::Command;
use zeroize::Zeroizing;

const SERVICE: &str = "hyprfiles-network";
const TIMEOUT: u64 = 12;

fn command(operation: &str, uri: &str) -> Command {
    let mut command = Command::new("secret-tool");
    command.arg(operation);
    if operation == "store" {
        command.arg(format!("--label=HyprFiles · {uri}"));
    }
    command.args(["service", SERVICE, "uri", uri]);
    command
}

pub async fn lookup(uri: &str) -> Result<Password, ()> {
    let output = backend::run(command("lookup", uri), TIMEOUT, 4096, None)
        .await
        .map_err(|_| ())?;
    let bytes = Zeroizing::new(output.stdout);
    if !output.status.success() || bytes.is_empty() {
        return Err(());
    }
    let password = std::str::from_utf8(&bytes).map_err(|_| ())?;
    Ok(Password::new(password.to_owned()))
}

pub async fn store(uri: &str, password: Password) -> Result<(), ()> {
    backend::run_with_secret(command("store", uri), TIMEOUT, password)
        .await
        .ok()
        .filter(|output| output.status.success())
        .map(|_| ())
        .ok_or(())
}

pub async fn forget(uri: &str) -> Result<(), ()> {
    let output = backend::run(command("clear", uri), TIMEOUT, 4096, None)
        .await
        .map_err(|_| ())?;
    if output.status.success() {
        return Ok(());
    }
    if output.status.code() != Some(1) || !output.stderr.is_empty() {
        return Err(());
    }

    // libsecret clears unlocked items only. Distinguish a locked item from an absent one.
    tokio::time::timeout(Duration::from_secs(4), async {
        let conn = zbus::Connection::session().await.map_err(|_| ())?;
        let proxy = zbus::Proxy::new(
            &conn,
            "org.freedesktop.secrets",
            "/org/freedesktop/secrets",
            "org.freedesktop.Secret.Service",
        )
        .await
        .map_err(|_| ())?;
        let attributes = HashMap::from([("service", SERVICE), ("uri", uri)]);
        type Paths = Vec<zbus::zvariant::OwnedObjectPath>;
        let (unlocked, locked): (Paths, Paths) = proxy
            .call("SearchItems", &(attributes,))
            .await
            .map_err(|_| ())?;
        if unlocked.is_empty() && locked.is_empty() {
            Ok(())
        } else {
            Err(())
        }
    })
    .await
    .map_err(|_| ())?
}
