use std::collections::HashMap;
use std::sync::Arc;

use tokio::sync::RwLock;
use zbus::fdo::{ManagedObjects, ObjectManagerProxy};
use zbus::names::OwnedInterfaceName;
use zbus::zvariant::{Array, ObjectPath, OwnedObjectPath, OwnedValue};

use crate::dbus::proxies::{Adapter1Proxy, Device1Proxy};

type PropertyMap = HashMap<String, OwnedValue>;
type InterfaceMap = HashMap<OwnedInterfaceName, PropertyMap>;

/// Representa um adaptador Bluetooth local (`org.bluez.Adapter1`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AdapterInfo {
    pub path: OwnedObjectPath,
    pub address: String,
    pub name: String,
    pub alias: String,
    pub powered: bool,
    pub discoverable: bool,
    pub discoverable_timeout: u32,
    pub pairable: bool,
    pub discovering: bool,
}

/// Representa um dispositivo Bluetooth descoberto ou pareado (`org.bluez.Device1`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BluetoothDevice {
    pub path: OwnedObjectPath,
    pub adapter_path: Option<OwnedObjectPath>,
    pub address: String,
    pub name: Option<String>,
    pub alias: String,
    pub icon: Option<String>,
    pub paired: bool,
    pub connected: bool,
    pub trusted: bool,
    pub blocked: bool,
    pub rssi: Option<i16>,
    pub battery: Option<u8>,
    pub uuids: Vec<String>,
}

/// Snapshot consolidado dos adaptadores e dispositivos gerenciados pelo BlueZ.
#[derive(Debug, Clone, Default)]
pub struct BluetoothSnapshot {
    pub adapters: Vec<AdapterInfo>,
    pub active_adapter: Option<AdapterInfo>,
    pub devices: Vec<BluetoothDevice>,
}

/// Gerenciador de alto nível para comunicação com o BlueZ via D-Bus.
#[derive(Clone)]
pub struct BluetoothManager {
    connection: zbus::Connection,
    object_manager: ObjectManagerProxy<'static>,
    active_adapter_path: Arc<RwLock<Option<OwnedObjectPath>>>,
}

impl BluetoothManager {
    /// Cria o gerenciador conectado ao `org.bluez` no System Bus e seleciona o primeiro adaptador disponível.
    pub async fn new(
        connection: zbus::Connection,
        preferred_adapter: Option<&str>,
    ) -> zbus::Result<Self> {
        let object_manager = ObjectManagerProxy::builder(&connection)
            .destination("org.bluez")?
            .path("/")?
            .build()
            .await?;

        let manager = Self {
            connection,
            object_manager,
            active_adapter_path: Arc::new(RwLock::new(None)),
        };
        manager.select_initial_adapter(preferred_adapter).await?;
        Ok(manager)
    }

    /// Retorna a conexão D-Bus subjacente.
    pub fn connection(&self) -> &zbus::Connection {
        &self.connection
    }

    /// Retorna o proxy do `ObjectManager` do BlueZ para escuta de sinais.
    pub fn object_manager(&self) -> &ObjectManagerProxy<'static> {
        &self.object_manager
    }

    /// Seleciona o adaptador ativo pelo caminho D-Bus ou nome curto (ex: `hci0`).
    pub async fn select_initial_adapter(
        &self,
        preferred_adapter: Option<&str>,
    ) -> zbus::Result<()> {
        let objects = self.object_manager.get_managed_objects().await?;
        let adapters = extract_adapters(&objects);

        let chosen = preferred_adapter
            .and_then(|pref| {
                adapters.iter().find(|a| {
                    a.path.as_str() == pref
                        || a.path.as_str().ends_with(&format!("/{pref}"))
                        || a.address.eq_ignore_ascii_case(pref)
                })
            })
            .or_else(|| adapters.first());

        *self.active_adapter_path.write().await = chosen.map(|a| a.path.clone());
        Ok(())
    }

    /// Coleta o snapshot atual de adaptadores e dispositivos do BlueZ.
    pub async fn snapshot(&self) -> zbus::Result<BluetoothSnapshot> {
        let objects = self.object_manager.get_managed_objects().await?;
        let active = self.active_adapter_path.read().await.clone();
        Ok(build_snapshot(&objects, active.as_ref()))
    }

    /// Liga ou desliga o rádio do adaptador ativo.
    pub async fn set_powered(&self, powered: bool) -> zbus::Result<()> {
        let adapter = self.active_adapter_proxy().await?;
        adapter.set_powered(powered).await
    }

    /// Inicia a descoberta de novos dispositivos no adaptador ativo.
    pub async fn start_discovery(&self) -> zbus::Result<()> {
        let adapter = self.active_adapter_proxy().await?;
        adapter.start_discovery().await
    }

    /// Interrompe a descoberta de dispositivos no adaptador ativo.
    pub async fn stop_discovery(&self) -> zbus::Result<()> {
        let adapter = self.active_adapter_proxy().await?;
        adapter.stop_discovery().await
    }

    /// Altera a visibilidade (`Discoverable`) e opcionalmente o timeout (0 = infinito).
    pub async fn set_discoverable(
        &self,
        discoverable: bool,
        timeout_secs: Option<u32>,
    ) -> zbus::Result<()> {
        let adapter = self.active_adapter_proxy().await?;
        if let Some(timeout) = timeout_secs {
            adapter.set_discoverable_timeout(timeout).await?;
        }
        adapter.set_discoverable(discoverable).await
    }

    /// Altera o nome público (`Alias`) do adaptador ativo.
    pub async fn set_adapter_alias(&self, alias: &str) -> zbus::Result<()> {
        let adapter = self.active_adapter_proxy().await?;
        adapter.set_alias(alias).await
    }

    /// Localiza um dispositivo por MAC, caminho D-Bus ou `Alias`.
    pub async fn resolve_device_path(&self, query: &str) -> zbus::Result<OwnedObjectPath> {
        let snap = self.snapshot().await?;
        find_device_path(&snap.devices, query).ok_or_else(|| {
            zbus::Error::Failure(format!("Dispositivo '{query}' não encontrado"))
        })
    }

    /// Conecta a um dispositivo Bluetooth.
    pub async fn connect_device(&self, path: ObjectPath<'_>) -> zbus::Result<()> {
        self.device_proxy(path).await?.connect().await
    }

    /// Desconecta um dispositivo Bluetooth.
    pub async fn disconnect_device(&self, path: ObjectPath<'_>) -> zbus::Result<()> {
        self.device_proxy(path).await?.disconnect().await
    }

    /// Pareia com um dispositivo e opcionalmente marca como `Trusted`.
    pub async fn pair_device(&self, path: ObjectPath<'_>, auto_trust: bool) -> zbus::Result<()> {
        let device = self.device_proxy(path).await?;
        device.pair().await?;
        if auto_trust {
            device.set_trusted(true).await?;
        }
        Ok(())
    }

    /// Remove (despareia/esquece) um dispositivo do adaptador ativo.
    pub async fn remove_device(&self, path: ObjectPath<'_>) -> zbus::Result<()> {
        let adapter = self.active_adapter_proxy().await?;
        adapter.remove_device(&path).await
    }

    /// Renomeia (`Alias`) um dispositivo conhecido/pareado.
    pub async fn set_device_alias(&self, path: ObjectPath<'_>, alias: &str) -> zbus::Result<()> {
        self.device_proxy(path).await?.set_alias(alias).await
    }

    /// Define se o dispositivo é confiável (`Trusted`) para reconexão automática.
    pub async fn set_trusted(&self, path: ObjectPath<'_>, trusted: bool) -> zbus::Result<()> {
        self.device_proxy(path).await?.set_trusted(trusted).await
    }

    /// Bloqueia ou desbloqueia um dispositivo (`Blocked`).
    pub async fn set_blocked(&self, path: ObjectPath<'_>, blocked: bool) -> zbus::Result<()> {
        self.device_proxy(path).await?.set_blocked(blocked).await
    }

    async fn device_proxy(&self, path: ObjectPath<'_>) -> zbus::Result<Device1Proxy<'static>> {
        Device1Proxy::builder(&self.connection)
            .path(path.to_owned())?
            .build()
            .await
    }

    async fn active_adapter_proxy(&self) -> zbus::Result<Adapter1Proxy<'_>> {
        let path = self
            .active_adapter_path
            .read()
            .await
            .clone()
            .ok_or_else(|| {
                zbus::Error::Failure("Nenhum adaptador Bluetooth disponível".to_string())
            })?;
        Adapter1Proxy::builder(&self.connection)
            .path(path)?
            .build()
            .await
    }
}

fn prop_string(props: &HashMap<String, OwnedValue>, key: &str) -> Option<String> {
    props
        .get(key)
        .and_then(|v| v.downcast_ref::<&str>().ok())
        .map(ToOwned::to_owned)
}

fn prop_bool(props: &HashMap<String, OwnedValue>, key: &str) -> bool {
    props
        .get(key)
        .and_then(|v| v.downcast_ref::<bool>().ok())
        .unwrap_or(false)
}

fn prop_u32(props: &HashMap<String, OwnedValue>, key: &str) -> u32 {
    props
        .get(key)
        .and_then(|v| v.downcast_ref::<u32>().ok())
        .unwrap_or(0)
}

fn prop_u8(props: &HashMap<String, OwnedValue>, key: &str) -> Option<u8> {
    props.get(key).and_then(|v| v.downcast_ref::<u8>().ok())
}

fn prop_i16(props: &HashMap<String, OwnedValue>, key: &str) -> Option<i16> {
    props.get(key).and_then(|v| v.downcast_ref::<i16>().ok())
}

fn prop_object_path(props: &HashMap<String, OwnedValue>, key: &str) -> Option<OwnedObjectPath> {
    props
        .get(key)
        .and_then(|v| v.downcast_ref::<ObjectPath<'_>>().ok())
        .map(|p| OwnedObjectPath::from(p.to_owned()))
}

fn find_iface<'a>(ifaces: &'a InterfaceMap, name: &str) -> Option<&'a PropertyMap> {
    ifaces
        .iter()
        .find(|(iface, _)| iface.as_str() == name)
        .map(|(_, props)| props)
}

fn prop_string_vec(props: &PropertyMap, key: &str) -> Vec<String> {
    let Some(val) = props.get(key) else {
        return Vec::new();
    };
    let Ok(arr) = val.downcast_ref::<Array<'_>>() else {
        return Vec::new();
    };
    arr.iter()
        .filter_map(|item| item.downcast_ref::<&str>().ok().map(ToOwned::to_owned))
        .collect()
}

fn extract_adapters(objects: &ManagedObjects) -> Vec<AdapterInfo> {
    let mut adapters: Vec<AdapterInfo> = objects
        .iter()
        .filter_map(|(path, ifaces)| {
            let props = find_iface(ifaces, "org.bluez.Adapter1")?;
            Some(AdapterInfo {
                path: path.clone(),
                address: prop_string(props, "Address").unwrap_or_default(),
                name: prop_string(props, "Name").unwrap_or_default(),
                alias: prop_string(props, "Alias").unwrap_or_default(),
                powered: prop_bool(props, "Powered"),
                discoverable: prop_bool(props, "Discoverable"),
                discoverable_timeout: prop_u32(props, "DiscoverableTimeout"),
                pairable: prop_bool(props, "Pairable"),
                discovering: prop_bool(props, "Discovering"),
            })
        })
        .collect();

    adapters.sort_by(|a, b| a.path.as_str().cmp(b.path.as_str()));
    adapters
}

fn build_snapshot(
    objects: &ManagedObjects,
    active_adapter_path: Option<&OwnedObjectPath>,
) -> BluetoothSnapshot {
    let adapters = extract_adapters(objects);
    let active_adapter = active_adapter_path
        .and_then(|path| adapters.iter().find(|a| &a.path == path).cloned())
        .or_else(|| adapters.first().cloned());

    let active_path = active_adapter.as_ref().map(|a| &a.path);

    let mut devices: Vec<BluetoothDevice> = objects
        .iter()
        .filter_map(|(path, ifaces)| {
            let props = find_iface(ifaces, "org.bluez.Device1")?;
            let adapter_path = prop_object_path(props, "Adapter");

            if let (Some(active), Some(dev_adapter)) = (active_path, adapter_path.as_ref())
                && dev_adapter != active
            {
                return None;
            }

            let battery = find_iface(ifaces, "org.bluez.Battery1")
                .and_then(|bat| prop_u8(bat, "Percentage"));

            let address = prop_string(props, "Address").unwrap_or_default();
            let name = prop_string(props, "Name");
            let alias = prop_string(props, "Alias")
                .or_else(|| name.clone())
                .unwrap_or_else(|| address.clone());

            Some(BluetoothDevice {
                path: path.clone(),
                adapter_path,
                address,
                name,
                alias,
                icon: prop_string(props, "Icon"),
                paired: prop_bool(props, "Paired"),
                connected: prop_bool(props, "Connected"),
                trusted: prop_bool(props, "Trusted"),
                blocked: prop_bool(props, "Blocked"),
                rssi: prop_i16(props, "RSSI"),
                battery,
                uuids: prop_string_vec(props, "UUIDs"),
            })
        })
        .collect();

    sort_devices(&mut devices);

    BluetoothSnapshot {
        adapters,
        active_adapter,
        devices,
    }
}

/// Procura um dispositivo por caminho D-Bus, endereço MAC ou alias.
pub fn find_device_path(devices: &[BluetoothDevice], query: &str) -> Option<OwnedObjectPath> {
    devices
        .iter()
        .find(|d| {
            d.path.as_str() == query
                || d.address.eq_ignore_ascii_case(query)
                || d.alias.eq_ignore_ascii_case(query)
        })
        .map(|d| d.path.clone())
}

/// Ordena dispositivos: conectados no topo, depois pareados, depois por RSSI decrescente e nome.
pub fn sort_devices(devices: &mut [BluetoothDevice]) {
    devices.sort_by(|a, b| {
        b.connected
            .cmp(&a.connected)
            .then_with(|| b.paired.cmp(&a.paired))
            .then_with(|| b.rssi.unwrap_or(i16::MIN).cmp(&a.rssi.unwrap_or(i16::MIN)))
            .then_with(|| a.alias.to_lowercase().cmp(&b.alias.to_lowercase()))
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_device(alias: &str, connected: bool, paired: bool, rssi: Option<i16>) -> BluetoothDevice {
        BluetoothDevice {
            path: OwnedObjectPath::try_from("/org/bluez/hci0/dev_00_00_00_00_00_00").unwrap(),
            adapter_path: None,
            address: "00:00:00:00:00:00".to_string(),
            name: Some(alias.to_string()),
            alias: alias.to_string(),
            icon: None,
            paired,
            connected,
            trusted: false,
            blocked: false,
            rssi,
            battery: None,
            uuids: Vec::new(),
        }
    }

    #[test]
    fn sort_orders_connected_then_paired_then_rssi() {
        let mut list = vec![
            make_device("Weak", false, false, Some(-80)),
            make_device("PairedOffline", false, true, None),
            make_device("Strong", false, false, Some(-45)),
            make_device("Headset", true, true, Some(-60)),
        ];

        sort_devices(&mut list);

        let names: Vec<&str> = list.iter().map(|d| d.alias.as_str()).collect();
        assert_eq!(names, vec!["Headset", "PairedOffline", "Strong", "Weak"]);
    }

    #[test]
    fn find_device_path_matches_address_and_alias_case_insensitively() {
        let mut dev = make_device("My Headphones", false, true, None);
        dev.address = "AA:BB:CC:DD:EE:FF".to_string();
        let list = [dev];

        assert!(find_device_path(&list, "aa:bb:cc:dd:ee:ff").is_some());
        assert!(find_device_path(&list, "my headphones").is_some());
        assert!(find_device_path(&list, "unknown").is_none());
    }
}
