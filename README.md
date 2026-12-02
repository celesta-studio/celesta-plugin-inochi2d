# celesta-plugin-inochi2d

A [Celesta](https://github.com/mika-f/celesta) content plugin (prototype)
that draws [Inochi2D](https://inochi2d.com/) puppets (`.inp`, `.inx`) in a
composition. [Inox2D](https://github.com/Inochi2D/inox2d), the Rust
implementation of Inochi2D, poses the puppet in the plugin's own process;
the plugin answers Celesta with the puppet's meshes, and Celesta draws them.

```tsx
import { Inochi2D } from '@celesta-plugin/inochi2d';

<Inochi2D
  src="./assets/Aka.inx"
  width={900}
  tracks={{
    'Head:: Yaw-Pitch': [
      { frame: 0, value: [0, 0] },
      { frame: 30, value: [1, 0] },
    ],
    'Eye:: Left:: Blink': [{ frame: 40, value: 0 }, { frame: 43, value: 1 }, { frame: 46, value: 0 }],
  }}
/>;
```

`parameters` holds parameters for the whole sequence and `tracks` keyframes
them on the sequence's frames, linear between keyframes, both by parameter
name, a number or `[x, y]`.

How it draws, what it covers, and how it was checked against Inochi2D are
in [docs/prototype.md](docs/prototype.md).

## Inox2D

The plugin builds on Inox2D's `celesta` branch in
[celesta-studio/inox2d](https://github.com/celesta-studio/inox2d): Inox2D's
`main` with the opacity, tint, and screen tint bindings, disabled nodes, and
nested composites of its open pull requests, and MeshGroups, Cubic
bindings, and Inochi2D 0.8.7's physics, which upstream does not have yet.
`Cargo.toml` pins a revision of that branch.

## Building

The plugin needs a Celesta with the mesh blends, groups, clear texture
edges, and mask sources Celesta added after 0.10.0. Until a release on
crates.io has them, build against a Celesta checkout that does, by pointing
Cargo at the checkout's crates in `.cargo/config.toml` (git-ignored; the
versions must match):

```toml
[patch.crates-io]
celesta-plugin = { path = "/path/to/celesta/crates/plugin" }
```

Then build the plugin directory with the checkout's script, after
`pnpm install && pnpm run build:runtime` in the checkout:

```bash
node /path/to/celesta/scripts/plugins/build.mts . --out dist
```

It builds the process and bundles the component module (`js/`) into
`dist/inochi2d`, which Celesta loads from `--plugin-dir dist` or
`CELESTA_PLUGIN_PATH`.

## Tests

```bash
cargo test
cargo clippy --all-targets -- -D warnings
pnpm --dir js install && pnpm --dir js test
```

`cargo test` runs the blend tables and the puppet JSON reader, and, with
Aka in `assets/`, checks node ids against the JSON's UUIDs.
`cargo run --release --example check -- <puppet>` checks that frames depend
only on their time and data.

Puppets are not in this repository. Inochi2D's example models (Aka and
Midori, seagetch, CC BY 4.0) can go in the git-ignored `assets/`.

## License

MIT or Apache-2.0, at your option (`LICENSE-MIT`, `LICENSE-APACHE`).
Inox2D is BSD-2-Clause (`LICENSE-inox2d`); the plugin directory ships all
three.
