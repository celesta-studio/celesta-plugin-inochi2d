//! Inox2D's draw calls collected instead of drawn: each Part a mesh with its
//! deformed vertices through its node's transform, each Composite a group,
//! and the mask sources around them.

use std::cell::RefCell;

use glam::{Vec2, vec2, vec4};
use inox2d::model::Model;
use inox2d::node::InoxNodeUuid;
use inox2d::node::components::{Mask, MaskMode, Masks};
use inox2d::node::drawables::{CompositeComponents, TexturedMeshComponents};
use inox2d::render::{CompositeRenderCtx, InoxRenderer, InoxRendererExt, TexturedMeshRenderCtx};

/// A mask source: its node, and whether it dodges.
pub(crate) type Source = (InoxNodeUuid, bool);

/// One Part drawn, as Inox2D asked for it.
pub(crate) struct Draw {
    pub(crate) node: InoxNodeUuid,
    pub(crate) as_mask: bool,
    pub(crate) opacity: f32,
    pub(crate) tint: [f32; 3],
    pub(crate) screen: [f32; 3],
    /// In the puppet's space.
    pub(crate) positions: Vec<Vec2>,
    /// Its mask's sources, in order.
    pub(crate) mask: Vec<Source>,
    /// The composite (an index into `Walk::composites`) it is drawn in.
    pub(crate) composite: Option<usize>,
    /// Filled when shapes are collected: albedo texture, UVs, triangles.
    pub(crate) shape: Option<(usize, Vec<Vec2>, Vec<u32>)>,
}

/// One Composite drawn.
pub(crate) struct CompositeDraw {
    pub(crate) node: InoxNodeUuid,
    pub(crate) opacity: f32,
    pub(crate) tint: [f32; 3],
    pub(crate) screen: [f32; 3],
    /// Its mask's sources, in order.
    pub(crate) mask: Vec<Source>,
}

#[derive(Default)]
pub(crate) struct Walk {
    pub(crate) draws: Vec<Draw>,
    pub(crate) composites: Vec<CompositeDraw>,
    /// Mask scopes: their sources, and whether sources are still being drawn.
    scopes: Vec<(Vec<Source>, bool)>,
    /// Whether the next mask source dodges.
    pending_dodge: bool,
    /// The composite being drawn.
    composite: Option<usize>,
}

impl Walk {
    /// The sources of the innermost mask scope whose content is drawn.
    fn mask(&self) -> Vec<Source> {
        self.scopes
            .iter()
            .rev()
            .find(|(_, defining)| !defining)
            .map(|(sources, _)| sources.clone())
            .unwrap_or_default()
    }
}

fn sources(masks: &Option<Masks>) -> Vec<Source> {
    masks.as_ref().map_or_else(Vec::new, |masks| {
        masks
            .masks
            .iter()
            .map(|mask| (mask.source, mask.mode == MaskMode::Dodge))
            .collect()
    })
}

struct Collector<'a> {
    model: &'a Model,
    with_shapes: bool,
    walk: RefCell<Walk>,
}

impl InoxRenderer for Collector<'_> {
    fn on_begin_masks(&self, _masks: &Masks) {
        self.walk.borrow_mut().scopes.push((Vec::new(), true));
    }
    fn on_begin_mask(&self, mask: &Mask) {
        self.walk.borrow_mut().pending_dodge = mask.mode == MaskMode::Dodge;
    }
    fn on_begin_masked_content(&self) {
        if let Some(scope) = self.walk.borrow_mut().scopes.last_mut() {
            scope.1 = false;
        }
    }
    fn on_end_mask(&self) {
        self.walk.borrow_mut().scopes.pop();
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
        if let Some((sources, true)) = walk.scopes.last_mut() {
            sources.push((node, pending_dodge));
        }
        // Inside a composite, the scope around it masks the composite as a
        // whole; a part's own masks, which Inox2D does not draw there, are
        // taken from its components.
        let mask = if walk.composite.is_some() {
            sources(&c.drawable.masks)
        } else {
            walk.mask()
        };
        let blending = &c.drawable.blending;
        let draw = Draw {
            node,
            as_mask,
            opacity: blending.opacity,
            tint: blending.tint.to_array(),
            screen: blending.screen_tint.to_array(),
            positions,
            mask,
            composite: walk.composite,
            shape: self.with_shapes.then(|| {
                (
                    c.texture.tex_albedo.raw(),
                    c.mesh.uvs.clone(),
                    c.mesh.indices.clone(),
                )
            }),
        };
        walk.draws.push(draw);
    }
    fn begin_composite_content(
        &self,
        as_mask: bool,
        c: &CompositeComponents,
        _ctx: &CompositeRenderCtx,
        node: InoxNodeUuid,
    ) {
        if as_mask {
            // A composite as a mask source: its parts mask one by one.
            return;
        }
        let mut walk = self.walk.borrow_mut();
        let blending = &c.drawable.blending;
        let composite = CompositeDraw {
            node,
            opacity: blending.opacity,
            tint: blending.tint.to_array(),
            screen: blending.screen_tint.to_array(),
            mask: walk.mask(),
        };
        walk.composite = Some(walk.composites.len());
        walk.composites.push(composite);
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

/// What drawing `model` as it stands would draw, with each Part's shape when
/// `with_shapes`.
pub(crate) fn collect(model: &Model, with_shapes: bool) -> Walk {
    let collector = Collector {
        model,
        with_shapes,
        walk: RefCell::new(Walk::default()),
    };
    collector.draw(&model.puppet);
    collector.walk.into_inner()
}
