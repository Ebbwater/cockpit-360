use serde_json::{Value, json};
use tokio::sync::broadcast;

use crate::channels::dbus::{DbusChannel, DbusOpenOptions, DbusSignal};
use crate::control::SuperuserPrompt;
use crate::error::CockpitError;
use crate::mux::CockpitClient;

const SUPERUSER_PATH: &str = "/superuser";
const SUPERUSER_IFACE: &str = "cockpit.Superuser";

/// Snapshot of Cockpit privilege elevation state from `/superuser`.
#[derive(Debug, Clone, Default)]
pub struct SuperuserState {
    /// Current active superuser method (`"none"`, `"init"`, `"root"`, `"sudo"`, `"polkit"`, etc.).
    pub current: String,
    /// Available superuser bridges (`["sudo", "polkit"]`, etc.).
    pub bridges: Vec<String>,
}

/// Helper wrapping Cockpit's internal `/superuser` (`cockpit.Superuser`) D-Bus endpoint.
#[derive(Clone)]
pub struct SuperuserController {
    dbus: DbusChannel,
}

impl SuperuserController {
    /// Opens the internal D-Bus channel and subscribes to `cockpit.Superuser.Prompt` and property updates.
    pub async fn connect(client: &CockpitClient) -> Result<Self, CockpitError> {
        let dbus = DbusChannel::open(client, DbusOpenOptions::internal()).await?;
        dbus.add_match(
            Some(SUPERUSER_PATH),
            Some(SUPERUSER_IFACE),
            Some("Prompt"),
            None,
        )
        .await?;
        dbus.add_match(
            Some(SUPERUSER_PATH),
            Some("org.freedesktop.DBus.Properties"),
            Some("PropertiesChanged"),
            None,
        )
        .await?;
        Ok(Self { dbus })
    }

    /// Queries current privilege state and available superuser bridges.
    pub async fn status(&self) -> Result<SuperuserState, CockpitError> {
        let props = self
            .dbus
            .get_all_properties(SUPERUSER_PATH, SUPERUSER_IFACE)
            .await?;
        let current = props
            .get("Current")
            .and_then(Value::as_str)
            .unwrap_or("none")
            .to_owned();
        let bridges = props
            .get("Bridges")
            .and_then(Value::as_array)
            .map(|arr| {
                arr.iter()
                    .filter_map(Value::as_str)
                    .map(str::to_owned)
                    .collect()
            })
            .unwrap_or_default();
        Ok(SuperuserState { current, bridges })
    }

    /// Initiates privilege elevation (`Start(name)`, typically `"any"`).
    ///
    /// Note: this call stays pending until authentication finishes or fails, while
    /// interactive `Prompt` signals arrive on [`Self::subscribe`].
    pub async fn start(&self, name: &str) -> Result<(), CockpitError> {
        self.dbus
            .call(
                SUPERUSER_PATH,
                SUPERUSER_IFACE,
                "Start",
                vec![json!(name)],
                Some("s"),
            )
            .await?;
        Ok(())
    }

    /// Answers an active `cockpit.Superuser.Prompt` challenge.
    pub async fn answer(&self, reply: &str) -> Result<(), CockpitError> {
        self.dbus
            .call(
                SUPERUSER_PATH,
                SUPERUSER_IFACE,
                "Answer",
                vec![json!(reply)],
                Some("s"),
            )
            .await?;
        Ok(())
    }

    /// Drops superuser privileges (`Stop()`).
    pub async fn stop(&self) -> Result<(), CockpitError> {
        self.dbus
            .call(SUPERUSER_PATH, SUPERUSER_IFACE, "Stop", vec![], Some(""))
            .await?;
        Ok(())
    }

    /// Subscribes to raw D-Bus signals on the internal `/superuser` channel.
    pub fn subscribe(&self) -> broadcast::Receiver<DbusSignal> {
        self.dbus.subscribe()
    }

    /// Parses a [`DbusSignal::Signal`] as a [`SuperuserPrompt`] if it is `cockpit.Superuser.Prompt`.
    pub fn parse_prompt(signal: &DbusSignal) -> Option<SuperuserPrompt> {
        let DbusSignal::Signal {
            interface,
            member,
            args,
            ..
        } = signal
        else {
            return None;
        };
        if interface != SUPERUSER_IFACE || member != "Prompt" {
            return None;
        }
        Some(SuperuserPrompt {
            message: args
                .first()
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_owned(),
            prompt: args.get(1).and_then(Value::as_str).unwrap_or("").to_owned(),
            default_value: args.get(2).and_then(Value::as_str).unwrap_or("").to_owned(),
            echo: args.get(3).and_then(Value::as_bool).unwrap_or(false),
            error: args.get(4).and_then(Value::as_str).unwrap_or("").to_owned(),
        })
    }
}
