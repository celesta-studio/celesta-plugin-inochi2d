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
//! - **Drawing.** Inox2D's draw calls are collected instead of drawn: each
//!   Part is a mesh (deformed vertices through its node's transform), each
//!   mask source clips the parts it masks. Composites are flattened into
//!   their children, and blend modes Celesta's meshes lack are drawn
//!   normally; the model's notices say so.

use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;
use std::sync::Arc;

use celesta_plugin::{
    ContentFrame, ContentProvider, MeshBlend, MeshFrame, MeshInfo, MeshMask, MeshModel, MeshState,
    ModelId, Notice, NoticeLevel, Opened, PluginError, TextureSource,
};
use glam::{Vec2, vec2, vec4};
use inox2d::formats::inp::parse_inp;
use inox2d::model::Model;
use inox2d::node::InoxNodeUuid;
use inox2d::node::components::{BlendMode, Mask, MaskMode, Masks};
use inox2d::node::drawables::{CompositeComponents, TexturedMeshComponents};
use inox2d::render::{CompositeRenderCtx, InoxRenderer, InoxRendererExt, TexturedMeshRenderCtx};
use inox2d::texture::decode_model_textures;
use serde::Deserialize;

/// The plugin's id.
pub const PLUGIN: &str = "inochi2d";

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
// Collecting draw calls

/// One Part drawn, as Inox2D asked for it.
struct Draw {
    node: InoxNodeUuid,
    as_mask: bool,
    blend: BlendMode,
    opacity: f32,
    tint: [f32; 3],
    screen: [f32; 3],
    /// In the puppet's space.
    positions: Vec<Vec2>,
    /// The mask sources around it, and whether they dodge.
    mask: Vec<(InoxNodeUuid, bool)>,
    /// The composite it is drawn in: its blend mode and opacity.
    composite: Option<(BlendMode, f32)>,
    /// The parts its composite drew before it, which ClipToLower and
    /// SliceFromLower clip it by.
    lower: Vec<InoxNodeUuid>,
    /// Filled at open only: albedo texture, UVs, and triangles.
    shape: Option<(usize, Vec<Vec2>, Vec<u32>)>,
}

#[derive(Default)]
struct Walk {
    draws: Vec<Draw>,
    /// Mask scopes: their sources, and whether sources are still being drawn.
    masks: Vec<(Vec<(InoxNodeUuid, bool)>, bool)>,
    /// The dodge flag of the next mask source.
    pending_dodge: bool,
    composite: Option<(BlendMode, f32)>,
    /// The parts drawn so far in the current composite.
    composite_parts: Vec<InoxNodeUuid>,
    composites: usize,
}

struct Collector<'a> {
    model: &'a Model,
    with_shapes: bool,
    walk: RefCell<Walk>,
}

impl InoxRenderer for Collector<'_> {
    fn on_begin_masks(&self, _masks: &Masks) {
        self.walk.borrow_mut().masks.push((Vec::new(), true));
    }
    fn on_begin_mask(&self, mask: &Mask) {
        self.walk.borrow_mut().pending_dodge = mask.mode == MaskMode::Dodge;
    }
    fn on_begin_masked_content(&self) {
        if let Some(scope) = self.walk.borrow_mut().masks.last_mut() {
            scope.1 = false;
        }
    }
    fn on_end_mask(&self) {
        self.walk.borrow_mut().masks.pop();
    }
    fn draw_textured_mesh_content(
        &self,
        as_mask: bool,
        c: &TexturedMeshComponents,
        ctx: &TexturedMeshRenderCtx,
        node: InoxNodeUuid,
    ) {
        let buffers = &self
            .model
            .puppet
            .render_ctx
            .as_ref()
            .expect("rendering is initialized")
            .vertex_buffers;
        let start = ctx.vert_offset as usize;
        let positions = (start..start + ctx.vert_len)
            .map(|i| {
                let p = buffers.verts[i] + buffers.deforms[i];
                let w = *c.transform * vec4(p.x, p.y, 0.0, 1.0);
                vec2(w.x, w.y)
            })
            .collect();
        let mut walk = self.walk.borrow_mut();
        let pending_dodge = walk.pending_dodge;
        // A source of the innermost mask scope, or content.
        if let Some((sources, true)) = walk.masks.last_mut() {
            sources.push((node, pending_dodge));
        }
        let mut mask = walk
            .masks
            .iter()
            .rev()
            .find(|(_, defining)| !defining)
            .map(|(sources, _)| sources.clone())
            .unwrap_or_default();
        // Inox2D draws a composite's parts without their masks; take them
        // from the part itself.
        if mask.is_empty()
            && !as_mask
            && walk.composite.is_some()
            && let Some(masks) = &c.drawable.masks
        {
            mask = masks
                .masks
                .iter()
                .map(|m| (m.source, m.mode == MaskMode::Dodge))
                .collect();
        }
        let blending = &c.drawable.blending;
        let draw = Draw {
            node,
            as_mask,
            blend: blending.mode,
            opacity: blending.opacity,
            tint: blending.tint.to_array(),
            screen: blending.screen_tint.to_array(),
            positions,
            mask,
            composite: walk.composite,
            lower: walk.composite_parts.clone(),
            shape: self.with_shapes.then(|| {
                (
                    c.texture.tex_albedo.raw(),
                    c.mesh.uvs.clone(),
                    c.mesh.indices.clone(),
                )
            }),
        };
        if walk.composite.is_some() && !as_mask {
            walk.composite_parts.push(node);
        }
        walk.draws.push(draw);
    }
    fn begin_composite_content(
        &self,
        _as_mask: bool,
        c: &CompositeComponents,
        _ctx: &CompositeRenderCtx,
        _node: InoxNodeUuid,
    ) {
        let mut walk = self.walk.borrow_mut();
        walk.composite = Some((c.drawable.blending.mode, c.drawable.blending.opacity));
        walk.composite_parts.clear();
        walk.composites += 1;
    }
    fn finish_composite_content(
        &self,
        _as_mask: bool,
        _c: &CompositeComponents,
        _ctx: &CompositeRenderCtx,
        _node: InoxNodeUuid,
    ) {
        self.walk.borrow_mut().composite = None;
    }
}

fn collect(model: &Model, with_shapes: bool) -> Walk {
    let collector = Collector {
        model,
        with_shapes,
        walk: RefCell::new(Walk::default()),
    };
    collector.draw(&model.puppet);
    collector.walk.into_inner()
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
    meshes: HashMap<InoxNodeUuid, usize>,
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

fn mesh_blend(draw: &Draw, unsupported: &mut BTreeMap<&'static str, usize>) -> MeshBlend {
    let mode = match (draw.composite, draw.blend) {
        (Some((BlendMode::Multiply, _)), BlendMode::Normal) => BlendMode::Multiply,
        (_, mode) => mode,
    };
    match mode {
        BlendMode::Normal => MeshBlend::NORMAL,
        BlendMode::Multiply => MeshBlend::Multiplicative,
        BlendMode::LinearDodge => MeshBlend::Additive,
        BlendMode::Screen => {
            *unsupported.entry("Screen").or_default() += 1;
            MeshBlend::NORMAL
        }
        BlendMode::ColorDodge => {
            *unsupported.entry("ColorDodge").or_default() += 1;
            MeshBlend::NORMAL
        }
        // Clipped by its composite's earlier parts instead (see `open`).
        BlendMode::ClipToLower | BlendMode::SliceFromLower if !draw.lower.is_empty() => {
            MeshBlend::NORMAL
        }
        BlendMode::ClipToLower => {
            *unsupported
                .entry("ClipToLower outside a composite")
                .or_default() += 1;
            MeshBlend::NORMAL
        }
        BlendMode::SliceFromLower => {
            *unsupported
                .entry("SliceFromLower outside a composite")
                .or_default() += 1;
            MeshBlend::NORMAL
        }
    }
}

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

/// Inochi2D samples outside a texture as transparent (clamp to a clear
/// border), and its meshes' UVs reach past the edges; Celesta clamps to the
/// edge pixels. So each texture gets a clear border as wide as its meshes'
/// UVs reach, and their UVs are moved onto the padded texture, with `v`
/// turned to count up from the bottom row as Celesta's do.
fn padded_textures(
    decoded: &[inox2d::texture::ShallowTexture],
    infos: &mut [MeshInfo],
) -> Vec<TextureSource> {
    // How far each texture's UVs reach past [0, 1], per axis.
    let mut reach = vec![[0.0f32; 2]; decoded.len()];
    for info in infos.iter() {
        let r = &mut reach[info.texture];
        for uv in &info.uvs {
            for axis in 0..2 {
                r[axis] = r[axis].max(-uv[axis]).max(uv[axis] - 1.0);
            }
        }
    }
    let pads: Vec<[u32; 2]> = decoded
        .iter()
        .zip(&reach)
        .map(|(t, r)| {
            let size = [t.width() as f32, t.height() as f32];
            [0, 1].map(|axis| (r[axis].min(1.0) * size[axis]).ceil() as u32 + 2)
        })
        .collect();
    for info in infos.iter_mut() {
        let t = &decoded[info.texture];
        let [px, py] = pads[info.texture];
        let (w, h) = (t.width() as f32, t.height() as f32);
        for uv in &mut info.uvs {
            let u = (uv[0] * w + px as f32) / (w + 2.0 * px as f32);
            let v = (uv[1] * h + py as f32) / (h + 2.0 * py as f32);
            *uv = [u, 1.0 - v];
        }
    }
    decoded
        .iter()
        .zip(&pads)
        .map(|(t, &[px, py])| {
            let (w, h) = (t.width(), t.height());
            let (pw, ph) = (w + 2 * px, h + 2 * py);
            let source = unpremultiply(t.pixels());
            let mut pixels = vec![0u8; (pw * ph * 4) as usize];
            for row in 0..h {
                let from = (row * w * 4) as usize;
                let to = (((row + py) * pw + px) * 4) as usize;
                pixels[to..to + (w * 4) as usize]
                    .copy_from_slice(&source[from..from + (w * 4) as usize]);
            }
            TextureSource::Rgba {
                width: pw,
                height: ph,
                pixels: Arc::new(pixels),
            }
        })
        .collect()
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
        let mut model = load(&bytes)?;
        step(&mut model, &Performance::default(), 0.0, 0.0)?;
        let walk = collect(&model, true);

        // The canvas: the rest pose's bounds with room around them.
        let (min, max) = walk
            .draws
            .iter()
            .flat_map(|d| d.positions.iter())
            .fold((Vec2::MAX, Vec2::MIN), |(a, b), p| (a.min(*p), b.max(*p)));
        if walk.draws.is_empty() {
            return Err(failed("the puppet draws nothing"));
        }
        let size = max - min;
        let canvas = (size * (1.0 + 2.0 * MARGIN)).ceil();
        let offset = -min + size * MARGIN;

        let decoded = decode_model_textures(model.textures.iter());
        if decoded.len() != model.textures.len() {
            return Err(failed("some of the puppet's textures could not be decoded"));
        }
        let mut meshes = HashMap::new();
        let mut infos = Vec::new();
        let mut rest = Vec::new();
        let mut unsupported = BTreeMap::new();
        let mut mixed_masks = 0;
        // Meshes in the order they are first drawn, sources before content.
        for draw in &walk.draws {
            if meshes.contains_key(&draw.node) {
                continue;
            }
            meshes.insert(draw.node, infos.len());
            let (texture, uvs, indices) = draw.shape.clone().expect("shapes were collected");
            infos.push(MeshInfo {
                texture,
                double_sided: true,
                // Inochi2D's, `v` down; padded and turned below.
                uvs: uvs.iter().map(|uv| [uv.x, uv.y]).collect(),
                indices,
                ..MeshInfo::default()
            });
            rest.push(draw.positions.clone());
        }
        let textures = padded_textures(&decoded, &mut infos);
        for draw in walk.draws.iter().filter(|d| !d.as_mask) {
            let index = meshes[&draw.node];
            infos[index].blend = mesh_blend(draw, &mut unsupported);
            let clip = matches!(
                draw.blend,
                BlendMode::ClipToLower | BlendMode::SliceFromLower
            );
            if clip && !draw.lower.is_empty() {
                // Where the composite's earlier parts drew (ClipToLower), or
                // everywhere else (SliceFromLower): their texture alpha
                // stands in for the composite canvas's.
                infos[index].mask = Some(MeshMask::meshes(
                    draw.lower.iter().map(|n| meshes[n]).collect(),
                    draw.blend == BlendMode::SliceFromLower,
                ));
            } else if !draw.mask.is_empty() {
                let dodge = draw.mask.iter().filter(|(_, d)| *d).count();
                let inverted = dodge == draw.mask.len();
                if dodge != 0 && !inverted {
                    mixed_masks += 1;
                }
                infos[index].mask = Some(MeshMask::meshes(
                    draw.mask
                        .iter()
                        .filter(|(_, d)| *d == inverted)
                        .filter_map(|(n, _)| meshes.get(n).copied())
                        .collect(),
                    inverted,
                ));
            }
        }

        let mut notices = credits(&model);
        if walk.composites > 0 {
            notices.push(Notice {
                level: NoticeLevel::Warning,
                message: format!(
                    "{} composite(s) are drawn as their parts, without their own canvas",
                    walk.composites
                ),
            });
        }
        for (mode, count) in &unsupported {
            notices.push(Notice {
                level: NoticeLevel::Warning,
                message: format!("{count} part(s) blended with {mode} are drawn normally"),
            });
        }
        if mixed_masks > 0 {
            notices.push(Notice {
                level: NoticeLevel::Warning,
                message: format!(
                    "{mixed_masks} part(s) with both masks and dodge masks use their masks only"
                ),
            });
        }

        let id = ModelId(self.next);
        self.next += 1;
        self.models.insert(
            id,
            Loaded {
                bytes,
                offset,
                meshes,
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
                textures: textures.into_iter().map(Into::into).collect(),
                meshes: infos,
                groups: vec![],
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
            if seen[index] {
                continue;
            }
            seen[index] = true;
            let composite_opacity = draw.composite.map_or(1.0, |(_, o)| o);
            states.push(MeshState {
                index,
                visible: true,
                opacity: draw.opacity * composite_opacity,
                multiply: draw.tint,
                screen: draw.screen,
                positions: place(&draw.positions),
            });
        }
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
        Ok(MeshFrame {
            meshes: states,
            groups: vec![],
        }
        .into())
    }

    fn close(&mut self, model: ModelId) {
        self.models.remove(&model);
    }
}
