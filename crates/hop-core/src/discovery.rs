use std::sync::{Arc, Mutex};

use iroh::{
    EndpointId,
    address_lookup::{AddressLookup, AddressLookupBuilderError, Error, Item},
    endpoint_info::{EndpointData, UserData},
};
use iroh_mdns_address_lookup::MdnsAddressLookup;

const SERVICE: &str = "hopshare";

type ItemStream = std::pin::Pin<
    Box<dyn futures_util::Stream<Item = std::result::Result<Item, Error>> + Send + 'static>,
>;

/// Adds the device name to LAN announcements only.
///
/// Setting the name on the endpoint itself would also publish it to iroh's
/// public DNS, because that publisher filters addresses but not user data.
///
/// The multicast sockets belong to the networks that were up when they were
/// opened, so [`restart`](Self::restart) replaces them after a change.
#[derive(Debug, Clone)]
pub struct NamedMdns(Arc<Shared>);

#[derive(Debug)]
struct Shared {
    id: EndpointId,
    label: Option<UserData>,
    advertise: bool,
    state: Mutex<State>,
}

#[derive(Debug)]
struct State {
    inner: MdnsAddressLookup,
    published: Option<EndpointData>,
}

fn open(id: EndpointId, advertise: bool) -> Result<MdnsAddressLookup, AddressLookupBuilderError> {
    MdnsAddressLookup::builder()
        .service_name(SERVICE)
        .advertise(advertise)
        .build(id)
}

impl NamedMdns {
    pub fn new(
        id: EndpointId,
        label: Option<UserData>,
        advertise: bool,
    ) -> Result<Self, AddressLookupBuilderError> {
        let state = Mutex::new(State {
            inner: open(id, advertise)?,
            published: None,
        });
        Ok(Self(Arc::new(Shared {
            id,
            label,
            advertise,
            state,
        })))
    }

    pub fn restart(&self) -> Result<(), AddressLookupBuilderError> {
        let inner = open(self.0.id, self.0.advertise)?;
        let mut state = self.0.state.lock().unwrap();
        if let Some(data) = &state.published {
            inner.publish(data);
        }
        state.inner = inner;
        Ok(())
    }

    pub fn current(&self) -> MdnsAddressLookup {
        self.0.state.lock().unwrap().inner.clone()
    }
}

impl AddressLookup for NamedMdns {
    fn publish(&self, data: &EndpointData) {
        let mut data = data.clone();
        data.set_user_data(self.0.label.clone());
        let mut state = self.0.state.lock().unwrap();
        state.inner.publish(&data);
        state.published = Some(data);
    }

    fn resolve(&self, id: EndpointId) -> Option<ItemStream> {
        self.current().resolve(id)
    }
}

/// `platform|name`, kept within the size limit for a discovery record.
pub fn label(platform: &str, name: &str) -> Option<UserData> {
    UserData::try_from(format!("{platform}|{}", short(name))).ok()
}

pub fn short(name: &str) -> &str {
    let mut end = name.len().min(120);
    while !name.is_char_boundary(end) {
        end -= 1;
    }
    &name[..end]
}

pub fn parse_label(data: Option<&UserData>) -> (String, String) {
    let text = data.map(|d| d.as_ref().to_string()).unwrap_or_default();
    match text.split_once('|') {
        Some((platform, name)) => (platform.into(), crate::protocol::clean_name(name)),
        None => (String::new(), "Unknown device".into()),
    }
}
