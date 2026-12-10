# Inochi2D plugin prototype

A content plugin that draws Inochi2D puppets (`.inp`, `.inx`) as 2D meshes.
Inox2D, the Rust implementation of Inochi2D, poses the puppet; the plugin
collects Inox2D's draw calls and answers them as Celesta's `MeshModel` and
`MeshFrame`. It began in Celesta's repository (`plugins/inochi2d`, with the
mesh blends, offscreen groups, clear texture edges, and mask sources Celesta
added for it) and moved here with its history. It is a prototype: Celesta's
user guide and skill do not describe it.

## Why Inox2D

- The Inochi2D 0.8.7 reference runtime (D) renders with OpenGL only. Its
  Overlay, Darken, ColorBurn, HardLight, SoftLight, and Difference blend
  modes need `KHR_blend_equation_advanced` and fall back to Normal without
  it (`inSetBlendMode` in `core/nodes/common.d`), so rendering through it
  would differ per GPU. Celesta draws instead, as it does for every mesh
  plugin.
- Inochi2D 0.9 (unreleased) returns a renderer-agnostic draw list through a
  C FFI, which fits Celesta's drawing well, but as of 2026-11 no 0.9 commit
  animates an existing (0.8, INP1) puppet: loading bindings is commented
  out on `main` and on the last commit its CI passed (`9cd0be6`). Worth
  checking again once 0.9 is released.
- Inox2D reads INP1 and lets a program collect draw calls without a GPU
  (`InoxRenderer`). What it lacked, the fork adds (below).

## Inox2D's fork

[celesta-studio/inox2d](https://github.com/celesta-studio/inox2d), branch
`celesta`: upstream `main` (`d4dd9dd`) with

- three open upstream pull requests merged: #116 (opacity, tint, and screen
  tint bindings), #114 (disabled nodes are not drawn), and #124 (composites
  hold all their descendants, and draw their parts' masks);
- params applied and deforms combined in a fixed order (a `HashMap`'s order
  changed the bits of a frame between processes once #116 applied every
  param);
- MeshGroups, ported from 0.8.7's `core/nodes/meshgroup/package.d`
  (`precalculate`, `setupChild`, `filterChildren`), rather than from the
  open #103/#120, which deformed children by any mesh above them;
- Cubic param bindings (0.8.7's `interpolateCubic`), which Inox2D dropped as
  an unknown interpolation;
- physics stepped as 0.8.7 steps it: a step of 0 still runs, and a physics
  node a MeshGroup moved anchors its next step where the move put it;
- physics starting at rest in the first frame's pose, which 0.8.7 does not
  do (below);
- what a malformed puppet hit as panics (meshes a MeshGroup cannot use,
  bindings on nodes that draw nothing, composites inside composites) drawn
  without them instead.

The plugin follows that branch, at the commit its `Cargo.lock` holds. The
fork's own changes could go
upstream as pull requests.

## The plugin

- Package and binary `celesta-plugin-inochi2d`, plugin id `inochi2d`.
- `<Inochi2D src parameters tracks>` (`js/src/index.ts`): the puppet as
  asset `model`; `parameters` held for the whole sequence and `tracks`
  keyframed on the sequence's frames, linear between keyframes, both by
  parameter name (`"Head:: Yaw-Pitch"`), a number or `[x, y]`. They become
  the data `{ tracks: { name: [{ time, value }] } }`, in seconds
  (`js/src/data.ts`).
- **Canvas.** Puppets have no canvas size: the layer is the rest pose's
  bounds with 15 % room on each side. A pose that leaves it is clipped.
- **Clock.** A frame is the puppet after `round(time × 120)` steps of
  1/120 s from 0 s, each step reading the tracks at its own time, so the
  tracks are sampled on that grid. A model keeps the puppet its last
  request ended on and steps on from it for a later time with the same
  data; any other request reloads the puppet and steps from 0 (Inox2D's
  `Puppet` cannot be cloned, so there are no checkpoints).
- **Physics starts at rest.** Each pendulum hangs still below its anchor in
  the first frame's pose. 0.8.7 starts each one below its parent's origin
  (it caches the node's transform before reading the node's own), so some
  swing as a puppet loads; in a video that swing would open every clip.
- **Meshes.** Every Part drawn at rest is a mesh, in first-drawn order;
  each frame lists the Parts drawn normally in Inox2D's draw order, then
  the rest hidden. Positions are the node's absolute transform applied to
  the vertices plus their deformation, moved onto the canvas.
- **Textures** are decoded by Inox2D (premultiplied in the file),
  unpremultiplied for Celesta, and sampled as clear outside [0, 1]
  (`outside: "clear"`), as Inochi2D's are.
- **Composites** are mesh groups: their opacity, tint (as multiply),
  screen tint, blend, and mask; the Parts drawn in them belong to them.
- **Blends** follow the 0.8.7 runtime: a Part as a GPU with
  `KHR_blend_equation_advanced` draws it, a Composite by the legacy states
  (`src/blends.rs`). Inox2D reads seven blend modes, so the plugin reads
  each node's `blend_mode` from the puppet's JSON (`src/puppet_json.rs`),
  matching nodes by the UUID Inox2D's `InoxNodeUuid` hashes.
- **Masks** are their sources in order, each masking or dodging, each with
  its source node's own `mask_threshold` (0.5 when absent), as 0.8.7 uses
  them; Inox2D keeps one threshold per masked part. A Composite as a mask
  source masks by its Parts one by one (Celesta does not draw masks by
  groups yet).
- **Notices.** The puppet's name, artist, rigger, copyright, and licence URL
  as one `info` notice; a `warning` for what is drawn approximately:
  Subtract, Inverse, and DestinationIn as `normal`, and a Composite's
  Lighten, ColorDodge, and Exclusion as the nearest formula.

## Checked against Inochi2D 0.8.7

Inochi2D 0.8.7, built `renderless` with LDC 1.43 (its renderless build
needs Composite's mask drawing guarded and OpenGL calls stubbed, as
textures still call it), prints every Part's drawn vertex positions after
a number of 1/120 s updates at given param values; a Rust program prints the
same from the fork, as the plugin collects them. On Aka and Midori
(Inochi2D's example models) and a third puppet with opacity-driven
expressions:

- physics off, 10 poses (rest, head, body, mouth, blink, and mixes): every
  part within 0.01;
- physics on, held 1 to 600 frames, and a head or body swinging every
  frame for up to 600 frames: every part within 0.01 once 0.8.7's own
  start (above) has settled, but for one part within 1.4 on a frame whose
  value fell exactly on a keypoint;
- with physics starting at rest, a still pose does not move from its first
  frame to its 120th, a posed first frame included.

This compares positions only: blend modes and masks are Celesta's to draw,
and were checked there.

## Other checks

On macOS 26 on Apple silicon (Metal):

- `cargo run --release --example check -- <puppet>`: Aka, Midori, and the
  third puppet open with 76, 81, and 57 meshes (3, 3, and 0 groups); 60
  frames asked in order and out of order are equal bit for bit, and two runs
  (two processes) print the same hash.
- Stills exported through Celesta's exporter with the plugin directory: Midori's eyes draw open with their irises, blink, and follow
  the head; her mouth follows `Mouth:: Shape`; her LinearDodge highlights
  are not white; the third puppet's expressions switch by opacity.

## Not done

- The embedded animations and automation (no example puppet has them; a
  component API for animations is to design).
- Physics props bound to params (`gravity`, `length`, and so on), emission
  strength, thresholds a param animates (`alphaThreshold`, which 0.8.7
  also leaves unchanged), and `mesh.origin`.
- A puppet state that can be saved and restored (checkpoints), for frames
  asked far back.
- Exact (0, 0) param values are still sent as (1e-6, 0), a workaround for
  Inox2D skipping them that the fork no longer needs.
- Tint order: Inochi2D screens then multiplies; Celesta multiplies then
  screens. They differ only when both are set.
- Usage rights (`meta.rights`) as warnings.
