use iroh::{
    EndpointId,
    address_lookup::{AddressLookup, Error, Item},
    endpoint_info::{EndpointData, UserData},
};
use iroh_mdns_address_lookup::MdnsAddressLookup;

pub const SERVICE: &str = "hopshare";

type ItemStream = std::pin::Pin<
    Box<dyn futures_util::Stream<Item = std::result::Result<Item, Error>> + Send + 'static>,
>;

/// Adds the device name to LAN announcements only.
///
/// Setting the name on the endpoint itself would also publish it to iroh's
/// public DNS, because that publisher filters addresses but not user data.
#[derive(Debug)]
pub struct NamedMdns {
    pub inner: MdnsAddressLookup,
    pub label: Option<UserData>,
}

impl AddressLookup for NamedMdns {
    fn publish(&self, data: &EndpointData) {
        let mut data = data.clone();
        data.set_user_data(self.label.clone());
        self.inner.publish(&data);
    }

    fn resolve(&self, id: EndpointId) -> Option<ItemStream> {
        self.inner.resolve(id)
    }
}

/// `platform|name`, kept within the size limit for a discovery record.
pub fn label(platform: &str, name: &str) -> Option<UserData> {
    let mut end = name.len().min(120);
    while !name.is_char_boundary(end) {
        end -= 1;
    }
    UserData::try_from(format!("{platform}|{}", &name[..end])).ok()
}

pub fn parse_label(data: Option<&UserData>) -> (String, String) {
    let text = data.map(|d| d.as_ref().to_string()).unwrap_or_default();
    match text.split_once('|') {
        Some((platform, name)) => (platform.into(), crate::protocol::clean_name(name)),
        None => (String::new(), "Unknown device".into()),
    }
}
