use tokio::sync::{mpsc, oneshot};
use zbus::interface;
use zbus::zvariant::{ObjectPath, OwnedObjectPath};

use crate::dbus::proxies::AgentManager1Proxy;

pub const AGENT_PATH: &str = "/org/justbluetooth/agent";

/// Erro D-Bus retornado pelo agente BlueZ quando o usuário rejeita ou cancela.
#[derive(Debug, zbus::DBusError)]
#[zbus(prefix = "org.bluez.Error")]
pub enum AgentError {
    Rejected(String),
    Canceled(String),
}

/// Eventos enviados pelo `org.bluez.Agent1` para a CLI ou UI.
#[derive(Debug)]
pub enum AgentEvent {
    RequestPinCode {
        device: OwnedObjectPath,
        responder: oneshot::Sender<Result<String, AgentError>>,
    },
    DisplayPinCode {
        device: OwnedObjectPath,
        pincode: String,
    },
    RequestPasskey {
        device: OwnedObjectPath,
        responder: oneshot::Sender<Result<u32, AgentError>>,
    },
    DisplayPasskey {
        device: OwnedObjectPath,
        passkey: u32,
        entered: u16,
    },
    RequestConfirmation {
        device: OwnedObjectPath,
        passkey: u32,
        responder: oneshot::Sender<Result<(), AgentError>>,
    },
    RequestAuthorization {
        device: OwnedObjectPath,
        responder: oneshot::Sender<Result<(), AgentError>>,
    },
    AuthorizeService {
        device: OwnedObjectPath,
        uuid: String,
        responder: oneshot::Sender<Result<(), AgentError>>,
    },
    Cancel,
    Release,
}

/// Implementação D-Bus de `org.bluez.Agent1` para pareamento interativo.
pub struct BluetoothAgent {
    tx: mpsc::UnboundedSender<AgentEvent>,
}

impl BluetoothAgent {
    pub fn new(tx: mpsc::UnboundedSender<AgentEvent>) -> Self {
        Self { tx }
    }

    async fn request<T>(&self, build: impl FnOnce(oneshot::Sender<Result<T, AgentError>>) -> AgentEvent) -> Result<T, AgentError> {
        let (resp_tx, resp_rx) = oneshot::channel();
        if self.tx.send(build(resp_tx)).is_err() {
            return Err(AgentError::Canceled("Agente indisponível".to_string()));
        }
        resp_rx
            .await
            .unwrap_or_else(|_| Err(AgentError::Canceled("Pareamento cancelado".to_string())))
    }
}

#[interface(name = "org.bluez.Agent1")]
impl BluetoothAgent {
    async fn release(&self) {
        let _ = self.tx.send(AgentEvent::Release);
    }

    async fn request_pin_code(&self, device: ObjectPath<'_>) -> Result<String, AgentError> {
        let dev = OwnedObjectPath::from(device.to_owned());
        self.request(|responder| AgentEvent::RequestPinCode {
            device: dev,
            responder,
        })
        .await
    }

    async fn display_pin_code(&self, device: ObjectPath<'_>, pincode: &str) {
        let _ = self.tx.send(AgentEvent::DisplayPinCode {
            device: OwnedObjectPath::from(device.to_owned()),
            pincode: pincode.to_string(),
        });
    }

    async fn request_passkey(&self, device: ObjectPath<'_>) -> Result<u32, AgentError> {
        let dev = OwnedObjectPath::from(device.to_owned());
        self.request(|responder| AgentEvent::RequestPasskey {
            device: dev,
            responder,
        })
        .await
    }

    async fn display_passkey(&self, device: ObjectPath<'_>, passkey: u32, entered: u16) {
        let _ = self.tx.send(AgentEvent::DisplayPasskey {
            device: OwnedObjectPath::from(device.to_owned()),
            passkey,
            entered,
        });
    }

    async fn request_confirmation(
        &self,
        device: ObjectPath<'_>,
        passkey: u32,
    ) -> Result<(), AgentError> {
        let dev = OwnedObjectPath::from(device.to_owned());
        self.request(|responder| AgentEvent::RequestConfirmation {
            device: dev,
            passkey,
            responder,
        })
        .await
    }

    async fn request_authorization(&self, device: ObjectPath<'_>) -> Result<(), AgentError> {
        let dev = OwnedObjectPath::from(device.to_owned());
        self.request(|responder| AgentEvent::RequestAuthorization {
            device: dev,
            responder,
        })
        .await
    }

    async fn authorize_service(
        &self,
        device: ObjectPath<'_>,
        uuid: &str,
    ) -> Result<(), AgentError> {
        let dev = OwnedObjectPath::from(device.to_owned());
        let uuid = uuid.to_string();
        self.request(|responder| AgentEvent::AuthorizeService {
            device: dev,
            uuid,
            responder,
        })
        .await
    }

    async fn cancel(&self) {
        let _ = self.tx.send(AgentEvent::Cancel);
    }
}

/// Exporta o `BluetoothAgent` no System Bus e registra-o como agente padrão do BlueZ.
pub async fn register_agent(
    connection: &zbus::Connection,
    tx: mpsc::UnboundedSender<AgentEvent>,
) -> zbus::Result<()> {
    let agent = BluetoothAgent::new(tx);
    connection.object_server().at(AGENT_PATH, agent).await?;

    let manager = AgentManager1Proxy::new(connection).await?;
    let path = ObjectPath::from_static_str_unchecked(AGENT_PATH);
    manager.register_agent(&path, "KeyboardDisplay").await?;
    manager.request_default_agent(&path).await?;
    Ok(())
}

/// Remove o registro do agente no BlueZ e no `ObjectServer`.
pub async fn unregister_agent(connection: &zbus::Connection) -> zbus::Result<()> {
    let manager = AgentManager1Proxy::new(connection).await?;
    let path = ObjectPath::from_static_str_unchecked(AGENT_PATH);
    let _ = manager.unregister_agent(&path).await;
    let _ = connection
        .object_server()
        .remove::<BluetoothAgent, _>(AGENT_PATH)
        .await;
    Ok(())
}
