# celesta-plugin-inochi2d

A [Celesta](https://github.com/mika-f/celesta) content plugin (prototype)
that draws [Inochi2D](https://inochi2d.com/) puppets (`.inp`, `.inx`) in a
composition. [Inox2D](https://github.com/Inochi2D/inox2d), the Rust
implementation of Inochi2D, poses the puppet in the plugin's own process;
the plugin answers Celesta with the puppet's meshes, and Celesta draws them.

```tsx
import { Inochi2D } from '@celesta-plugin/celesta-studio.inochi2d';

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

The plugin's id is `celesta-studio.inochi2d`, the name it has on
[registry.celesta.studio](https://registry.celesta.studio).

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
`Cargo.toml` follows that branch, and `Cargo.lock` holds the commit the
plugin builds with; `cargo update -p inox2d` moves it to the branch's latest.

## Building

The plugin needs Celesta 0.11 or later, the first with the mesh blends,
groups, clear texture edges, and mask sources it draws with. Its process
builds from `celesta-plugin` on crates.io; its component module needs a
Celesta 0.11 checkout, as the `@celesta.studio/*` packages are not on npm.
Build the plugin directory with the checkout's script, after
`pnpm install && pnpm run build:runtime` in the checkout:

```bash
node /path/to/celesta/scripts/plugins/build.mts . --out dist
```

It builds the process and bundles the component module (`js/`) into
`dist/celesta-studio.inochi2d`, which Celesta loads from `--plugin-dir dist` or
`CELESTA_PLUGIN_PATH`.

## Releases

CI (`.github/workflows/ci.yml`) lints and tests the plugin and packages it
for `linux-x86_64`, `macos-aarch64`, and `windows-x86_64`, with the Celesta
release `.github/celesta-version` pins. `scripts/package.py` writes each
target's archives: the one registry.celesta.studio takes, and a download
with the `celesta-studio.inochi2d` folder at its root. It needs that Celesta checkout, with
`pnpm install && pnpm run build:runtime` run in it:

```bash
python3 scripts/package.py --celesta /path/to/celesta --targets linux-x86_64 macos-aarch64 windows-x86_64
```

A release is a tag `v<version>`, where the version is the one `Cargo.toml`,
`plugin.json`, and `js/package.json` all give. `.github/workflows/release.yml`
then builds every target, attaches the downloads to a GitHub release, and,
when the repository variable `REGISTRY_PUBLISH` is `true`, attests the
registry archives and publishes them to registry.celesta.studio with
[`celesta-studio/publish-plugin-action`](https://github.com/celesta-studio/publish-plugin-action).
The registry takes them from that workflow because this repository and
`release.yml` are registered there for `celesta-studio.inochi2d` (Trusted
Publishing), so keep the file's name.

The plugin's version is its own, apart from Celesta's. Each Celesta minor
release still needs a release of the plugin: the manifest's `celesta` range
ends before the next minor (`>=0.11.0, <0.12.0`). Bump `celesta-plugin` in
`Cargo.toml` and `.github/celesta-version`, and the plugin's version in the
three files and `Cargo.lock` together.

## Tests

```bash
cargo test
cargo clippy --all-targets -- -D warnings
pnpm --dir js install && pnpm --dir js test
python3 -m unittest discover -s scripts
```

`cargo test` runs the blend tables and the puppet JSON reader, and, with
Aka in `assets/`, checks node ids against the JSON's UUIDs.
`cargo run --release --example check -- <puppet>` checks that frames depend
only on their time and data.

Puppets are not in this repository. Inochi2D's example models (Aka and
Midori, seagetch, CC BY 4.0) can go in the git-ignored `assets/`.

## License

MIT or Apache-2.0, at your option (`LICENSE-MIT`, `LICENSE-APACHE`).
Inox2D is BSD-2-Clause (`LICENSE-inox2d`), so the plugin as distributed is
`(MIT OR Apache-2.0) AND BSD-2-Clause`, as `plugin.json` gives it. The plugin
directory ships all three, and a released one also the license texts of the
other crates its program is built from, under `licenses/rust/`, with the list
in `licenses/rust-packages.json`.
