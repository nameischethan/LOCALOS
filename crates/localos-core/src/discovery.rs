//! mDNS / DNS-SD discovery (`_localos._tcp.local.`).
//!
//! Each device advertises its ID (certificate fingerprint), display name and
//! port. Browsing results feed the peer registry in `Node`; nothing found here
//! is trusted until the user approves a pairing.

use std::collections::HashMap;
use std::net::IpAddr;

use mdns_sd::{ServiceDaemon, ServiceEvent, ServiceInfo};

use crate::error::Result;
use crate::model::SERVICE_TYPE;

/// What the browser reports back to the node.
pub enum DiscoveryEvent {
    Resolved {
        id: String,
        name: String,
        kind: String,
        addrs: Vec<IpAddr>,
        port: u16,
        fullname: String,
    },
    Removed {
        fullname: String,
    },
}

pub struct Discovery {
    daemon: ServiceDaemon,
    registered_fullname: Option<String>,
}

pub struct Advertisement {
    pub id: String,
    pub name: String,
    /// `None` hides the device type from the network.
    pub kind: Option<String>,
    pub port: u16,
}

impl Discovery {
    pub fn new() -> Result<Discovery> {
        Ok(Discovery {
            daemon: ServiceDaemon::new()?,
            registered_fullname: None,
        })
    }

    /// Start advertising this device. Replaces any previous advertisement.
    pub fn advertise(&mut self, ad: &Advertisement) -> Result<()> {
        self.stop_advertising();
        let instance = format!("localos-{}", ad.id.chars().take(12).collect::<String>());
        let host = format!("{instance}.local.");
        let mut props: HashMap<String, String> = HashMap::new();
        props.insert("id".into(), ad.id.clone());
        props.insert("name".into(), ad.name.clone());
        props.insert("v".into(), crate::model::PROTOCOL_VERSION.to_string());
        if let Some(kind) = &ad.kind {
            props.insert("kind".into(), kind.clone());
        }
        let info = ServiceInfo::new(SERVICE_TYPE, &instance, &host, "", ad.port, props)?
            .enable_addr_auto();
        let fullname = info.get_fullname().to_string();
        self.daemon.register(info)?;
        self.registered_fullname = Some(fullname);
        Ok(())
    }

    pub fn stop_advertising(&mut self) {
        if let Some(fullname) = self.registered_fullname.take() {
            if let Err(e) = self.daemon.unregister(&fullname) {
                log::warn!("mDNS unregister failed: {e}");
            }
        }
    }

    /// Start browsing. Events are delivered to `on_event` on a background thread.
    pub fn browse<F>(&self, own_id: String, on_event: F) -> Result<()>
    where
        F: Fn(DiscoveryEvent) + Send + 'static,
    {
        let receiver = self.daemon.browse(SERVICE_TYPE)?;
        std::thread::Builder::new()
            .name("localos-mdns-browse".into())
            .spawn(move || {
                while let Ok(event) = receiver.recv() {
                    match event {
                        ServiceEvent::ServiceResolved(info) => {
                            let Some(id) = info.get_property_val_str("id").map(str::to_string)
                            else {
                                continue;
                            };
                            if id == own_id || id.len() != 64 {
                                continue;
                            }
                            let name = info
                                .get_property_val_str("name")
                                .unwrap_or("Unknown device")
                                .to_string();
                            let kind = info
                                .get_property_val_str("kind")
                                .unwrap_or("unknown")
                                .to_string();
                            let addrs: Vec<IpAddr> = info.get_addresses().iter().copied().collect();
                            on_event(DiscoveryEvent::Resolved {
                                id,
                                name,
                                kind,
                                addrs,
                                port: info.get_port(),
                                fullname: info.get_fullname().to_string(),
                            });
                        }
                        ServiceEvent::ServiceRemoved(_ty, fullname) => {
                            on_event(DiscoveryEvent::Removed { fullname })
                        }
                        _ => {}
                    }
                }
            })
            .map_err(crate::error::CoreError::from)?;
        Ok(())
    }

    pub fn shutdown(&mut self) {
        self.stop_advertising();
        let _ = self.daemon.shutdown();
    }
}
