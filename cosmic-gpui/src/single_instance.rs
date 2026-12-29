// SPDX-License-Identifier: MPL-2.0

//! Keeps one instance of an app running and forwards later launches to it,
//! over the same `org.freedesktop.DbusActivation` interface libcosmic uses.

use std::collections::HashMap;

use futures::channel::mpsc;
use zbus::Variant as Value;
use zbus::fdo::{RequestNameFlags, RequestNameReply};

/// A request from a later launch of the same app.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Activation {
    /// Launched with nothing to do in particular.
    Activate { token: Option<String> },
    /// Launched to perform `action`.
    Action {
        action: String,
        args: Vec<String>,
        token: Option<String>,
    },
}

pub enum Instance {
    /// Another instance was running and has been told to act. Exit now.
    Forwarded,
    /// This is the only instance. Keep the connection alive to stay so.
    Primary(zbus::Connection, mpsc::UnboundedReceiver<Activation>),
}

struct Server(mpsc::UnboundedSender<Activation>);

fn token(platform_data: &HashMap<&str, Value<'_>>) -> Option<String> {
    match platform_data.get("activation-token") {
        Some(Value::Str(token)) => Some(token.to_string()),
        _ => None,
    }
}

#[zbus::interface(name = "org.freedesktop.DbusActivation")]
impl Server {
    fn activate(&self, platform_data: HashMap<&str, Value<'_>>) {
        self.0
            .unbounded_send(Activation::Activate {
                token: token(&platform_data),
            })
            .ok();
    }

    fn open(&self, _uris: Vec<&str>, platform_data: HashMap<&str, Value<'_>>) {
        self.activate(platform_data);
    }

    fn activate_action(
        &self,
        action_name: &str,
        parameter: Vec<&str>,
        platform_data: HashMap<&str, Value<'_>>,
    ) {
        self.0
            .unbounded_send(Activation::Action {
                action: action_name.to_string(),
                args: parameter.into_iter().map(str::to_string).collect(),
                token: token(&platform_data),
            })
            .ok();
    }
}

/// Becomes the instance that owns `app_id` on the session bus, or else passes
/// `action` to the instance that does.
///
/// Must run inside the async runtime that the app's zbus is built for.
pub async fn single_instance(app_id: &str, action: Option<&str>) -> zbus::Result<Instance> {
    let path = format!("/{}", app_id.replace('.', "/"));
    let connection = zbus::Connection::session().await?;
    let (sender, receiver) = mpsc::unbounded();
    // Serve before asking for the name, so no activation can arrive unheard.
    connection
        .object_server()
        .at(path.as_str(), Server(sender))
        .await?;
    match connection
        .request_name_with_flags(app_id, RequestNameFlags::DO_NOT_QUEUE)
        .await
    {
        Ok(RequestNameReply::PrimaryOwner) => Ok(Instance::Primary(connection, receiver)),
        Ok(_) | Err(zbus::Error::NameTaken) => {
            forward(&connection, app_id, &path, action).await?;
            Ok(Instance::Forwarded)
        }
        Err(error) => Err(error),
    }
}

async fn forward(
    connection: &zbus::Connection,
    app_id: &str,
    path: &str,
    action: Option<&str>,
) -> zbus::Result<()> {
    let mut platform_data: HashMap<&str, Value<'_>> = HashMap::new();
    if let Ok(token) = std::env::var("XDG_ACTIVATION_TOKEN") {
        platform_data.insert("activation-token", token.into());
    }
    if let Ok(id) = std::env::var("DESKTOP_STARTUP_ID") {
        platform_data.insert("desktop-startup-id", id.into());
    }
    let interface = Some("org.freedesktop.DbusActivation");
    match action {
        Some(action) => {
            let args: Vec<&str> = Vec::new();
            connection
                .call_method(
                    Some(app_id),
                    path,
                    interface,
                    "ActivateAction",
                    &(action, args, platform_data),
                )
                .await?;
        }
        None => {
            connection
                .call_method(Some(app_id), path, interface, "Activate", &(platform_data,))
                .await?;
        }
    }
    Ok(())
}
