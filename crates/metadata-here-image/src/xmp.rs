use metadata_here_core::Entry;

/// Lists an XMP packet's properties, or the packet itself when it has none readable.
pub fn entries(packet: &[u8]) -> Vec<Entry> {
    let entries = metadata_here_core::xmp::entries(packet);
    if entries.is_empty() { vec![Entry::binary("XMP", "XMPPacket", packet.len())] } else { entries }
}
