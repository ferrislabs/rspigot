use crate::table::Tables;
use rspigot_protocol::Protocol;

pub(crate) fn tables(protocol: Protocol) -> Option<&'static Tables> {
    match protocol {
        Protocol::V26_3 => None,
    }
}
