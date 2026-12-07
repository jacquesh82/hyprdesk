//! Connexions réseau.

use super::*;

impl App {
    pub(super) fn net_action(
        &mut self,
        id: window::Id,
        browser: &mut Browser,
        action: NetAction,
    ) -> Task<Message> {
        match action {
            NetAction::NetworkEnabled(protocol, enabled) => {
                self.settings
                    .plugins
                    .network
                    .retain(|plugin| *plugin != protocol);
                if enabled {
                    self.settings.plugins.network.push(protocol);
                }
                return self.save_settings(id);
            }
            NetAction::Connect(protocol) => {
                if self.settings.plugins.network.contains(&protocol) {
                    browser.status = None;
                    browser.dialog = Some(Dialog::Connect(NetworkForm::new(protocol)));
                    return focus_input(input_id(id, "server"));
                }
            }
            NetAction::OpenSavedConnection(uri) => {
                if self.network_busy() {
                    return Task::none();
                }
                let plugins = &self.settings.plugins;
                let Some(profile) = plugins.connections.iter().find(|saved| saved.uri == uri)
                else {
                    return Task::none();
                };
                if !plugins.network.contains(&profile.protocol) {
                    browser.status = Some(
                        self.lang
                            .get("Enable the corresponding network plugin first")
                            .into(),
                    );
                    return Task::none();
                }
                if let Some(path) = self
                    .net
                    .mounts
                    .iter()
                    .find(|mount| mount.server.uri == uri)
                    .and_then(|mount| mount.path.clone())
                {
                    browser.dialog = None;
                    return self.navigate(id, browser, Place::Local(path), true);
                }
                browser.dialog = Some(Dialog::Connect(NetworkForm::saved(profile.clone())));
                return self.action(id, browser, Action::Net(NetAction::SubmitConnection));
            }
            NetAction::ForgetConnection(uri) => {
                if self.network_busy() {
                    return Task::none();
                }
                let connections = &mut self.settings.plugins.connections;
                if connections
                    .iter()
                    .any(|saved| saved.uri == uri && saved.password_saved)
                {
                    browser.status = None;
                    let message = self.lang.get("The saved password could not be removed. Unlock the keyring and try again.").to_owned();
                    return self.network_task(id, async move {
                        crate::keyring::forget(&uri).await.map_err(|()| message)?;
                        Ok(NetworkChange::Forgotten(uri))
                    });
                }
                connections.retain(|saved| saved.uri != uri);
                return self.save_settings(id);
            }
            NetAction::RememberConnection(remember) => {
                if let Some(Dialog::Connect(form)) = &mut browser.dialog {
                    form.remember = remember;
                }
            }
            NetAction::ConnectAddress(value) => {
                if let Some(Dialog::Connect(form)) = &mut browser.dialog {
                    form.address = value;
                    form.shares = None;
                    form.use_keyring = false;
                    browser.status = None;
                }
            }
            NetAction::ConnectPassword(value) => {
                if let Some(Dialog::Connect(form)) = &mut browser.dialog {
                    form.credentials.password = value;
                    form.shares = None;
                }
            }
            NetAction::ConnectDomain(value) => {
                if let Some(Dialog::Connect(form)) = &mut browser.dialog {
                    form.credentials.domain = value;
                    form.shares = None;
                }
            }
            NetAction::ConnectGuest(value) => {
                if let Some(Dialog::Connect(form)) = &mut browser.dialog {
                    form.credentials.anonymous = value;
                    form.shares = None;
                    if value {
                        form.credentials.password = Default::default();
                    }
                }
            }
            action @ (NetAction::SubmitConnection | NetAction::ConnectShare(_)) => {
                let Some(Dialog::Connect(form)) = &mut browser.dialog else {
                    return Task::none();
                };
                if self.net.job.is_some() || !self.settings.plugins.network.contains(&form.protocol)
                {
                    return Task::none();
                }
                if let NetAction::ConnectShare(share) = action {
                    let Some(uri) = form
                        .shares
                        .as_ref()
                        .filter(|shares| shares.contains(&share))
                        .and_then(|_| network::Server::parse(form.protocol, &form.address).ok())
                        .and_then(|server| server.smb_share_uri(&share))
                    else {
                        return Task::none();
                    };
                    form.address = uri;
                    form.shares = None;
                }
                match network::Server::parse(form.protocol, &form.address) {
                    Ok(server) if server.is_smb_root() => {
                        browser.status = None;
                        form.shares = None;
                        let credentials = form.credentials.clone();
                        let address = form.address.clone();
                        return self.network_task(id, async move {
                            network::list_smb_shares(&server, credentials)
                                .await
                                .map(|shares| NetworkChange::SmbShares { address, shares })
                        });
                    }
                    Ok(server) => {
                        browser.status = None;
                        let credentials = network::Credentials {
                            password: std::mem::take(&mut form.credentials.password),
                            ..form.credentials.clone()
                        };
                        let password_saved = self
                            .settings
                            .plugins
                            .connections
                            .iter()
                            .any(|saved| saved.uri == server.uri && saved.password_saved);
                        let remember = form.remember && self.settings_valid;
                        let use_keyring = std::mem::take(&mut form.use_keyring);
                        let keyring_error = self.lang
                            .get("The saved password is unavailable. Unlock the keyring or enter the password.")
                            .to_owned();
                        return self.network_task(id, async move {
                            network::connect(
                                server,
                                credentials,
                                remember,
                                password_saved,
                                use_keyring,
                                &keyring_error,
                            )
                            .await
                            .map(NetworkChange::Mounted)
                        });
                    }
                    Err(error) => browser.status = Some(error),
                }
            }
            NetAction::Disconnect(uri) => {
                if self.net.job.is_some() {
                    return Task::none();
                }
                let Some(mount) = self
                    .net
                    .mounts
                    .iter()
                    .find(|mount| mount.server.uri == uri)
                    .cloned()
                else {
                    return Task::none();
                };
                browser.status = None;
                return self.network_task(id, async move {
                    network::unmount(&mount)
                        .await
                        .map(|()| NetworkChange::Unmounted(uri))
                });
            }
            NetAction::CancelConnection => {
                if let Some(cancel) = self.net.job.as_mut().and_then(|job| job.cancel.take()) {
                    let _ = cancel.send(());
                }
            }
        }
        Task::none()
    }
}
