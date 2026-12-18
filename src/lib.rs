//! The Inochi2D content plugin (prototype): Inochi2D puppets (`.inp`,
//! `.inx`) posed by Inox2D and handed to Celesta as 2D meshes.
//!
//! - **Posing.** Inox2D deforms the puppet from its parameters and steps its
//!   SimplePhysics. A frame is the puppet after a fixed number of steps on a
//!   120 Hz grid from the layer's 0 s, with every parameter read from the
//!   data's tracks at each step's time, so a frame depends only on the time
//!   and the data. A model keeps the puppet its last request ended on and
//!   steps on from it when the next request is later with the same data;
//!   otherwise it reloads the puppet and steps from 0.
//! - **Drawing.** Inox2D's draw calls are collected instead of drawn
//!   (`collect`): each Part is a mesh, each Composite a group, each mask an
//!   ordered list of mask and dodge sources with their thresholds. Blend
//!   modes follow the Inochi2D 0.8.7 runtime (`blends`), read from the
//!   puppet's JSON (`puppet_json`) as Inox2D reads only seven. Textures are
//!   sampled as clear outside [0, 1], as Inochi2D's are.

use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;
use std::sync::Arc;

use celesta_plugin::{
    ContentFrame, ContentProvider, GroupState, MaskMode, MaskSource, MaskTarget, MeshBlend,
    MeshFrame, MeshGroup, MeshInfo, MeshMask, MeshModel, MeshState, MeshTexture, ModelId, Notice,
    NoticeLevel, Opened, PluginError, SpaceInputs, TextureOutside, TextureSource,
};
use glam::{Vec2, vec2};
use inox2d::formats::inp::parse_inp;
use inox2d::model::Model;
use inox2d::node::InoxNodeUuid;
use inox2d::texture::decode_model_textures;
use serde::Deserialize;

mod blends;
mod collect;
mod puppet_json;

use collect::{Source, collect};
use puppet_json::{NodeProps, node_id, node_props};

/// The plugin's id: `<publisher>.<name>`, as registry.celesta.studio names
/// a plugin published from outside Celesta's own repository.
pub const PLUGIN: &str = "celesta-studio.inochi2d";

/// Physics steps a second.
const STEPS_PER_SECOND: f64 = 120.0;

/// Room around the rest pose's bounds, as a fraction of their size, for the
/// puppet to move into.
const MARGIN: f32 = 0.15;

fn failed(message: impl Into<String>) -> PluginError {
    PluginError::Failed {
        plugin: PLUGIN.to_string(),
        message: message.into(),
    }
}

// ---------------------------------------------------------------------------
// Performance data

/// A parameter's value: one axis, or both of a 2D parameter.
#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(untagged)]
enum Value {
    One(f32),
    Two([f32; 2]),
}

impl Value {
    fn vec(self) -> Vec2 {
        match self {
            Value::One(x) => vec2(x, 0.0),
            Value::Two([x, y]) => vec2(x, y),
        }
    }
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Key {
    /// Seconds on the layer's clock.
    time: f64,
    value: Value,
}

/// What a frame's `data` says: parameter tracks, linear between keys and
/// held before the first and after the last.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Performance {
    #[serde(default)]
    tracks: BTreeMap<String, Vec<Key>>,
}

impl Performance {
    fn values_at(&self, time: f64) -> impl Iterator<Item = (&str, Vec2)> {
        self.tracks.iter().filter_map(move |(name, keys)| {
            let first = keys.first()?;
            let after = keys.partition_point(|k| k.time <= time);
            let value = if after == 0 {
                first.value.vec()
            } else if after == keys.len() {
                keys[after - 1].value.vec()
            } else {
                let (a, b) = (&keys[after - 1], &keys[after]);
                let f = ((time - a.time) / (b.time - a.time)) as f32;
                a.value.vec().lerp(b.value.vec(), f)
            };
            Some((name.as_str(), value))
        })
    }
}

// ---------------------------------------------------------------------------
// Models

/// A puppet stepped up to some step for some data.
struct Cursor {
    model: Model,
    step: u64,
    data: String,
}

struct Loaded {
    bytes: Arc<Vec<u8>>,
    /// Added to puppet coordinates to put them on the canvas.
    offset: Vec2,
    /// Each Part's mesh.
    meshes: HashMap<InoxNodeUuid, usize>,
    /// Each Composite's group.
    groups: HashMap<InoxNodeUuid, usize>,
    /// Each mesh's rest positions, for one a frame does not draw.
    rest: Vec<Vec<Vec2>>,
    cursor: Option<Cursor>,
}

fn load(bytes: &[u8]) -> Result<Model, PluginError> {
    let mut model =
        parse_inp(bytes).map_err(|e| failed(format!("could not read the puppet: {e}")))?;
    let puppet = &mut model.puppet;
    puppet.init_transforms();
    puppet.init_rendering();
    puppet.init_params();
    puppet.init_physics();
    Ok(model)
}

/// Runs one step: parameters at `time`, physics over `dt`.
fn step(
    model: &mut Model,
    performance: &Performance,
    time: f64,
    dt: f32,
) -> Result<(), PluginError> {
    let puppet = &mut model.puppet;
    puppet.begin_frame();
    let params = puppet.param_ctx.as_mut().expect("params are initialized");
    for (name, value) in performance.values_at(time) {
        // Inox2D skips a parameter whose value is exactly (0, 0), which
        // leaves it at its rest pose even when (0, 0) is not its default
        // (Aka's `Mouth:: Shape` rests at (1, 1)). A value a hair off zero
        // is drawn as zero.
        let value = if value == Vec2::ZERO {
            vec2(1e-6, 0.0)
        } else {
            value
        };
        params
            .set(name, value)
            .map_err(|_| failed(format!("the puppet has no parameter \"{name}\"")))?;
    }
    puppet.end_frame(dt);
    Ok(())
}

/// Inochi Creator stores textures premultiplied; Celesta takes straight
/// alpha.
fn unpremultiply(pixels: &[u8]) -> Vec<u8> {
    let mut out = pixels.to_vec();
    for px in out.as_chunks_mut::<4>().0 {
        let a = px[3] as u32;
        if a > 0 && a < 255 {
            for c in &mut px[..3] {
                *c = ((*c as u32 * 255 + a / 2) / a).min(255) as u8;
            }
        }
    }
    out
}

fn credits(model: &Model) -> Vec<Notice> {
    let meta = &model.puppet.meta;
    // Inochi Creator pads some of these with NULs (Midori's do); an empty
    // one says nothing.
    let given = |value: &Option<String>| {
        value
            .as_deref()
            .map(|v| {
                v.trim_matches(|c: char| c == '\0' || c.is_whitespace())
                    .to_string()
            })
            .filter(|v| !v.is_empty())
    };
    let mut parts = Vec::new();
    if let Some(name) = given(&meta.name) {
        parts.push(format!("\"{name}\""));
    }
    if let Some(artist) = given(&meta.artist) {
        parts.push(format!("art by {artist}"));
    }
    if let Some(rigger) = given(&meta.rigger) {
        parts.push(format!("rigged by {rigger}"));
    }
    if let Some(copyright) = given(&meta.copyright) {
        parts.push(copyright);
    }
    if let Some(url) = given(&meta.license_url) {
        parts.push(format!("license: {url}"));
    }
    if parts.is_empty() {
        return Vec::new();
    }
    vec![Notice {
        level: NoticeLevel::Info,
        message: format!("Inochi2D puppet: {}", parts.join(", ")),
    }]
}

/// The mask a part or composite's `sources` make: each a mesh the model
/// has, masking or dodging, with its source's own threshold. Sources that
/// are not meshes (a composite masking as a whole) are left out.
fn mask_of(
    sources: &[Source],
    meshes: &HashMap<InoxNodeUuid, usize>,
    props: &HashMap<u32, NodeProps>,
) -> Option<MeshMask> {
    let sources: Vec<MaskSource> = sources
        .iter()
        .filter_map(|(node, dodge)| {
            Some(MaskSource {
                target: MaskTarget::Mesh(*meshes.get(node)?),
                mode: if *dodge {
                    MaskMode::Dodge
                } else {
                    MaskMode::Mask
                },
                threshold: Some(
                    props
                        .get(&node_id(*node))
                        .map_or(0.5, |props| props.mask_threshold),
                ),
            })
        })
        .collect();
    (!sources.is_empty()).then_some(MeshMask {
        sources,
        inverted: false,
    })
}

#[derive(Default)]
pub struct InochiProvider {
    next: u64,
    models: BTreeMap<ModelId, Loaded>,
}

impl ContentProvider for InochiProvider {
    fn open(
        &mut self,
        plugin: &str,
        assets: &BTreeMap<String, PathBuf>,
    ) -> Result<Opened, PluginError> {
        if plugin != PLUGIN {
            return Err(PluginError::UnknownPlugin(plugin.to_string()));
        }
        let path = assets
            .get("model")
            .ok_or_else(|| failed("the layer has no \"model\" asset"))?;
        let bytes = Arc::new(
            std::fs::read(path)
                .map_err(|e| failed(format!("could not read {}: {e}", path.display())))?,
        );
        let props = node_props(&bytes).map_err(failed)?;
        let mut model = load(&bytes)?;
        step(&mut model, &Performance::default(), 0.0, 0.0)?;
        let walk = collect(&model, true);

        // The canvas: the rest pose's bounds with room around them.
        if walk.draws.is_empty() {
            return Err(failed("the puppet draws nothing"));
        }
        let (min, max) = walk
            .draws
            .iter()
            .flat_map(|d| d.positions.iter())
            .fold((Vec2::MAX, Vec2::MIN), |(a, b), p| (a.min(*p), b.max(*p)));
        let size = max - min;
        let canvas = (size * (1.0 + 2.0 * MARGIN)).ceil();
        let offset = -min + size * MARGIN;

        let decoded = decode_model_textures(model.textures.iter());
        if decoded.len() != model.textures.len() {
            return Err(failed("some of the puppet's textures could not be decoded"));
        }
        let textures = decoded
            .iter()
            .map(|texture| MeshTexture {
                source: TextureSource::Rgba {
                    width: texture.width(),
                    height: texture.height(),
                    pixels: Arc::new(unpremultiply(texture.pixels())),
                },
                outside: TextureOutside::Clear,
            })
            .collect();

        let blend_mode = |node: InoxNodeUuid| {
            props
                .get(&node_id(node))
                .map_or("Normal", |props| props.blend_mode.as_str())
        };
        let mut warnings: BTreeMap<String, usize> = BTreeMap::new();
        // Meshes in the order they are first drawn, sources before content.
        let mut meshes = HashMap::new();
        let mut infos = Vec::new();
        let mut rest = Vec::new();
        for draw in &walk.draws {
            if meshes.contains_key(&draw.node) {
                continue;
            }
            meshes.insert(draw.node, infos.len());
            let (texture, uvs, indices) = draw.shape.clone().expect("shapes were collected");
            infos.push(MeshInfo {
                texture,
                double_sided: true,
                // Celesta counts `v` up from the bottom row.
                uvs: uvs.iter().map(|uv| [uv.x, 1.0 - uv.y]).collect(),
                indices,
                ..MeshInfo::default()
            });
            rest.push(draw.positions.clone());
        }
        let mut groups = HashMap::new();
        let mut group_infos = Vec::new();
        for composite in &walk.composites {
            if groups.contains_key(&composite.node) {
                continue;
            }
            let mode = blend_mode(composite.node);
            let (blend, nearest) = blends::composite_blend(mode);
            if nearest {
                *warnings
                    .entry(format!(
                        "composite(s) blended with {mode} are drawn as {blend:?}"
                    ))
                    .or_default() += 1;
            }
            groups.insert(composite.node, group_infos.len());
            group_infos.push(MeshGroup {
                parent: None,
                blend,
                mask: mask_of(&composite.mask, &meshes, &props),
            });
        }
        for draw in walk.draws.iter().filter(|draw| !draw.as_mask) {
            let index = meshes[&draw.node];
            let mode = blend_mode(draw.node);
            infos[index].blend = blends::part_blend(mode).unwrap_or_else(|| {
                *warnings
                    .entry(format!("part(s) blended with {mode} are drawn normally"))
                    .or_default() += 1;
                MeshBlend::NORMAL
            });
            infos[index].mask = mask_of(&draw.mask, &meshes, &props);
            infos[index].group = draw
                .composite
                .map(|composite| groups[&walk.composites[composite].node]);
        }

        let mut notices = credits(&model);
        notices.extend(warnings.into_iter().map(|(message, count)| Notice {
            level: NoticeLevel::Warning,
            message: format!("{count} {message}"),
        }));

        let id = ModelId(self.next);
        self.next += 1;
        self.models.insert(
            id,
            Loaded {
                bytes,
                offset,
                meshes,
                groups,
                rest,
                cursor: Some(Cursor {
                    model,
                    step: 0,
                    data: "null".into(),
                }),
            },
        );
        Ok(Opened {
            model: id,
            content: MeshModel {
                canvas: canvas.to_array(),
                textures,
                meshes: infos,
                groups: group_infos,
            }
            .into(),
            notices,
        })
    }

    fn frame(
        &mut self,
        model: ModelId,
        time: f64,
        data: &serde_json::Value,
        // The shared 3D space a scene is drawn in; meshes have none.
        _space: Option<&SpaceInputs>,
    ) -> Result<ContentFrame, PluginError> {
        let loaded = self
            .models
            .get_mut(&model)
            .ok_or(PluginError::UnknownModel(model))?;
        let performance: Performance = if data.is_null() {
            Performance::default()
        } else {
            serde_json::from_value(data.clone()).map_err(|e| failed(format!("bad data: {e}")))?
        };
        let key = serde_json::to_string(&data).unwrap_or_default();
        let target = (time.max(0.0) * STEPS_PER_SECOND).round() as u64;

        let mut cursor = match loaded.cursor.take() {
            Some(c) if c.data == key && c.step <= target => c,
            _ => {
                let mut model = load(&loaded.bytes)?;
                step(&mut model, &performance, 0.0, 0.0)?;
                Cursor {
                    model,
                    step: 0,
                    data: key,
                }
            }
        };
        let dt = (1.0 / STEPS_PER_SECOND) as f32;
        while cursor.step < target {
            cursor.step += 1;
            step(
                &mut cursor.model,
                &performance,
                cursor.step as f64 / STEPS_PER_SECOND,
                dt,
            )?;
        }
        let walk = collect(&cursor.model, false);
        loaded.cursor = Some(cursor);

        let offset = loaded.offset;
        let place = |positions: &[Vec2]| {
            positions
                .iter()
                .map(|p| (*p + offset).to_array())
                .collect::<Vec<_>>()
        };
        let mut states = Vec::new();
        let mut seen = vec![false; loaded.rest.len()];
        let mut source_positions: HashMap<usize, &Vec<Vec2>> = HashMap::new();
        for draw in &walk.draws {
            let Some(&index) = loaded.meshes.get(&draw.node) else {
                continue;
            };
            if draw.as_mask {
                source_positions.insert(index, &draw.positions);
                continue;
            }
            if std::mem::replace(&mut seen[index], true) {
                continue;
            }
            states.push(MeshState {
                index,
                visible: true,
                opacity: draw.opacity,
                multiply: draw.tint,
                screen: draw.screen,
                positions: place(&draw.positions),
            });
        }
        // Meshes not drawn this frame still mask: listed hidden, last.
        for (index, done) in seen.iter().enumerate() {
            if !done {
                let positions = source_positions
                    .get(&index)
                    .copied()
                    .unwrap_or(&loaded.rest[index]);
                states.push(MeshState {
                    index,
                    visible: false,
                    opacity: 1.0,
                    multiply: [1.0; 3],
                    screen: [0.0; 3],
                    positions: place(positions),
                });
            }
        }
        let mut groups: Vec<GroupState> = Vec::new();
        for composite in &walk.composites {
            let Some(&index) = loaded.groups.get(&composite.node) else {
                continue;
            };
            if groups.iter().any(|group| group.index == index) {
                continue;
            }
            groups.push(GroupState {
                index,
                visible: true,
                opacity: composite.opacity,
                multiply: composite.tint,
                screen: composite.screen,
            });
        }
        Ok(MeshFrame {
            meshes: states,
            groups,
        }
        .into())
    }

    fn close(&mut self, model: ModelId) {
        self.models.remove(&model);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Aka (seagetch, CC BY 4.0), which is not in the repository: put it in
    /// `assets/` to run the tests that need a puppet.
    fn aka() -> Option<Vec<u8>> {
        std::fs::read(concat!(env!("CARGO_MANIFEST_DIR"), "/assets/Aka.inx")).ok()
    }

    #[test]
    fn node_id_reads_the_uuid() {
        let Some(bytes) = aka() else {
            eprintln!("skipped: no assets/Aka.inx");
            return;
        };
        let props = node_props(&bytes).unwrap();
        let mut model = load(&bytes).unwrap();
        step(&mut model, &Performance::default(), 0.0, 0.0).unwrap();
        let walk = collect(&model, false);
        assert!(!walk.draws.is_empty());
        for draw in &walk.draws {
            assert!(
                props.contains_key(&node_id(draw.node)),
                "{}",
                node_id(draw.node)
            );
        }
    }
}
