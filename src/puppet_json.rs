//! What the plugin reads from a puppet's JSON itself, because Inox2D does
//! not give it: each node's blend mode (Inox2D reads seven and turns the
//! rest into Normal) and its mask threshold as a mask source (Inox2D keeps
//! one per masked part, while Inochi2D 0.8.7 uses each source's own).

use std::collections::HashMap;
use std::hash::{Hash, Hasher};

use inox2d::node::InoxNodeUuid;
use serde::Deserialize;

/// What the plugin reads of one node.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct NodeProps {
    pub(crate) blend_mode: String,
    /// Its alpha threshold when it masks others.
    pub(crate) mask_threshold: f32,
}

#[derive(Deserialize)]
struct Puppet {
    nodes: Node,
}

#[derive(Deserialize)]
struct Node {
    uuid: u32,
    #[serde(default)]
    blend_mode: Option<String>,
    #[serde(default)]
    mask_threshold: Option<f32>,
    #[serde(default)]
    children: Vec<Node>,
}

/// Every node's props, by UUID, from an INP file's bytes: the magic
/// `TRNSRTS\0`, the JSON's length (big-endian `u32`), then the JSON.
pub(crate) fn node_props(bytes: &[u8]) -> Result<HashMap<u32, NodeProps>, String> {
    let rest = bytes
        .strip_prefix(b"TRNSRTS\0")
        .ok_or("not an Inochi2D puppet")?;
    let length = rest
        .first_chunk::<4>()
        .map(|length| u32::from_be_bytes(*length) as usize)
        .ok_or("the puppet ends before its JSON")?;
    let json = rest
        .get(4..4 + length)
        .ok_or("the puppet ends inside its JSON")?;
    let puppet: Puppet =
        serde_json::from_slice(json).map_err(|e| format!("the puppet's JSON: {e}"))?;
    let mut props = HashMap::new();
    let mut nodes = vec![&puppet.nodes];
    while let Some(node) = nodes.pop() {
        props.insert(
            node.uuid,
            NodeProps {
                blend_mode: node
                    .blend_mode
                    .clone()
                    .unwrap_or_else(|| "Normal".to_owned()),
                mask_threshold: node.mask_threshold.unwrap_or(0.5),
            },
        );
        nodes.extend(&node.children);
    }
    Ok(props)
}

/// The `u32` Inox2D's node id holds, which it does not expose: its derived
/// `Hash` writes that one number, which this hasher keeps.
pub(crate) fn node_id(id: InoxNodeUuid) -> u32 {
    #[derive(Default)]
    struct Keep(u32);
    impl Hasher for Keep {
        fn finish(&self) -> u64 {
            u64::from(self.0)
        }
        fn write(&mut self, _bytes: &[u8]) {
            unreachable!("InoxNodeUuid hashes one u32")
        }
        fn write_u32(&mut self, value: u32) {
            self.0 = value;
        }
    }
    let mut keep = Keep::default();
    id.hash(&mut keep);
    keep.0
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An INP file holding `json` and no textures.
    fn inp(json: &str) -> Vec<u8> {
        let mut bytes = b"TRNSRTS\0".to_vec();
        bytes.extend_from_slice(&(json.len() as u32).to_be_bytes());
        bytes.extend_from_slice(json.as_bytes());
        bytes.extend_from_slice(b"TEX_SECT");
        bytes.extend_from_slice(&0u32.to_be_bytes());
        bytes
    }

    #[test]
    fn node_props_reads_the_json() {
        let json = r#"{"nodes": {"uuid": 1, "type": "Node", "children": [
            {"uuid": 7, "type": "Part", "blend_mode": "Multiply", "mask_threshold": 0.25},
            {"uuid": 9, "type": "Part"}
        ]}}"#;
        let props = node_props(&inp(json)).unwrap();
        assert_eq!(props[&7].blend_mode, "Multiply");
        assert_eq!(props[&7].mask_threshold, 0.25);
        assert_eq!(props[&9].blend_mode, "Normal");
        assert_eq!(props[&9].mask_threshold, 0.5);
        assert_eq!(props[&1].blend_mode, "Normal");
    }

    #[test]
    fn node_props_refuses_what_is_not_a_puppet() {
        assert!(node_props(b"not a puppet").is_err());
    }
}
