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
groups, clear texture edges, and mask sources it draws with.
[`@celesta.studio/plugin-build`](https://www.npmjs.com/package/@celesta.studio/plugin-build),
Celesta's build for plugins in repositories of their own, builds it for this
computer's target: the process with Cargo, and the component module (`js/`)
bundled with esbuild, its declarations checked against the
`@celesta.studio/*` packages installed here. It needs Node.js and pnpm (the
versions `mise.toml` pins) and Rust:

```bash
pnpm install
pnpm build
```

It writes the plugin folder to `dist/celesta-studio.inochi2d`, which Celesta
loads from `--plugin-dir dist` or `CELESTA_PLUGIN_PATH`. On Windows,
`.cargo/config.toml` links the C runtime statically, so the program needs no
Visual C++ runtime.

The manifest's `celesta` range, the Celesta versions the plugin is meant
for, is the one `plugin.json` gives, as it is: from the first Celesta with
what the plugin uses, up to the release it is expected to work with. It is
not a promise. The build fails unless the range includes the version of
`@celesta.studio/plugin-build` and of the `celesta-plugin` crate
`Cargo.lock` holds.

## Releases

CI (`.github/workflows/ci.yml`) lints and tests the plugin and builds it for
`linux-x86_64`, `macos-aarch64`, and `windows-x86_64`, each writing its
archives:

```bash
pnpm exec celesta-plugin-build --targets linux-x86_64,macos-aarch64,windows-x86_64 \
  --registry dist/registry --download dist/release
```

`dist/registry/celesta-studio.inochi2d/<target>.zip` is the archive
registry.celesta.studio takes, and
`dist/release/celesta-plugin-inochi2d-<version>-<target>.zip` a download
with the plugin folder at its root.

A release is a tag `v<version>`, where the version is the one `Cargo.toml`,
`plugin.json`, and `package.json` all give. `.github/workflows/release.yml`
then builds every target, attaches the downloads to a GitHub release, and,
when the repository variable `REGISTRY_PUBLISH` is `true`, attests the
registry archives and publishes them to registry.celesta.studio with
[`celesta-studio/publish-plugin-action`](https://github.com/celesta-studio/publish-plugin-action).
The registry takes them from that workflow because this repository and
`release.yml` are registered there for `celesta-studio.inochi2d` (Trusted
Publishing), so keep the file's name.

The plugin's version is its own, apart from Celesta's: bump it in the three
files and `Cargo.lock` together. A Celesta release outside `plugin.json`'s
range needs a release of the plugin with the range moved; one inside it
needs none.

## Tests

```bash
cargo test
cargo clippy --all-targets -- -D warnings
pnpm install
pnpm test
```

`pnpm test` type-checks the component module and runs its tests.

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
