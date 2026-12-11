// Builds the plugin for this system's target and packages it.
//
//   node scripts/package.mts --celesta <checkout> [--targets <t>,<t>...] [--out dist] [--version <v>]
//
// Run `pnpm install` here first. It writes, under --out:
//
// - plugin/<id>/, the plugin folder Celesta loads (`--plugin-dir dist/plugin`
//   or CELESTA_PLUGIN_PATH);
// - registry/<id>/<target>.zip, the archive registry.celesta.studio takes
//   (publish-plugin-action sends it): the folder's contents at the root;
// - release/<cargo package>-<version>-<target>.zip, a download for the
//   GitHub release, with the folder at the root.
//
// The program is built with Cargo, statically linked to the C runtime on
// Windows so it needs no Visual C++ runtime DLLs. The component module is
// bundled with esbuild, leaving `react` and `@celesta.studio/*` to the
// Celesta that loads it, and its declarations are checked against the
// project types of the Celesta checkout --celesta names (`pnpm install &&
// pnpm run build:runtime` run there), until those packages are on npm.
//
// The manifest names the program of every target in --targets (all three by
// default), so each target's archive carries the same celesta-plugin.json.
// Its `celesta` range is plugin.json's, as it is; the build fails unless it
// includes the checkout's version and the celesta-plugin crate Cargo.lock
// holds.

import { spawnSync } from 'node:child_process';
import type { SpawnSyncOptions } from 'node:child_process';
import { copyFileSync, cpSync, existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { createRequire } from 'node:module';
import { basename, dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { parseArgs } from 'node:util';

import { build } from 'esbuild';

import {
  RUST_TARGETS,
  checkRange,
  licenseTexts,
  lockedVersion,
  manifestText,
  programPath,
  readPluginSource,
  shippedPackages,
  targetOf,
  workspaceVersion,
  zipPlugin,
} from './plugin.mts';
import type { CargoMetadata } from './plugin.mts';

const root = resolve(dirname(fileURLToPath(import.meta.url)), '..');
const require = createRequire(import.meta.url);

// A failure, of this script's checks or of what plugin.mts reads, is shown as
// its message alone, and fails the run once every `finally` has run (the
// declarations' scratch folder is removed).
process.on('uncaughtException', (error) => {
  console.error(`package.mts: ${error instanceof Error ? error.message : String(error)}`);
  process.exitCode = 1;
});

function fail(message: string): never {
  throw new Error(message);
}

/** Runs `command`, its standard error always shown; its standard output is returned with `{ stdio: 'pipe' }`, shown otherwise. */
function run(command: string, args: string[], options: SpawnSyncOptions = {}): string {
  console.log(`> ${command} ${args.join(' ')}`);
  const result = spawnSync(command, args, {
    encoding: 'utf8',
    ...options,
    stdio: ['ignore', options.stdio === 'pipe' ? 'pipe' : 'inherit', 'inherit'],
  });
  if (result.error) fail(`${command}: ${result.error.message}`);
  if (result.status !== 0) fail(`${command} exited with ${result.status}`);
  return String(result.stdout ?? '');
}

const { values } = parseArgs({
  options: {
    celesta: { type: 'string' },
    targets: { type: 'string', default: Object.keys(RUST_TARGETS).join(',') },
    out: { type: 'string', default: 'dist' },
    version: { type: 'string' },
  },
});
if (values.celesta === undefined) fail('--celesta <checkout> is required');
const celesta = resolve(values.celesta);
const out = resolve(values.out);
const targets = values.targets.split(/[\s,]+/).filter(Boolean);
for (const target of targets) {
  if (!(target in RUST_TARGETS)) fail(`unknown target ${target}; the targets are ${Object.keys(RUST_TARGETS).join(', ')}`);
}
const target = targetOf(process.platform, process.arch);
if (!targets.includes(target)) fail(`this system builds ${target}, which --targets leaves out`);

// plugin.json, and the versions it must agree with.
const source = readPluginSource(readFileSync(join(root, 'plugin.json'), 'utf8'), 'plugin.json');
const metadata = JSON.parse(
  run('cargo', ['metadata', '--manifest-path', join(root, 'Cargo.toml'), '--locked', '--format-version', '1', '--filter-platform', RUST_TARGETS[target]], { stdio: 'pipe' }),
) as CargoMetadata;
const crate = metadata.packages.find(({ id }) => id === metadata.resolve.root);
if (crate === undefined || crate.name !== source.cargoPackage) fail(`Cargo.toml's package is not plugin.json's cargoPackage ${source.cargoPackage}`);
const moduleVersion = (JSON.parse(readFileSync(join(root, 'js', 'package.json'), 'utf8')) as { version: string }).version;
for (const [file, version] of [['Cargo.toml', crate.version], ['js/package.json', moduleVersion]]) {
  if (version !== source.version) fail(`${file} gives ${version}, but plugin.json gives ${source.version}`);
}
if (values.version !== undefined && values.version !== source.version) fail(`plugin.json gives ${source.version}, not ${values.version}`);
const checkoutVersion = workspaceVersion(readFileSync(join(celesta, 'Cargo.toml'), 'utf8'));
const crateVersion = lockedVersion(readFileSync(join(root, 'Cargo.lock'), 'utf8'), 'celesta-plugin');
try {
  checkRange(source.celesta, [checkoutVersion, crateVersion]);
} catch (error) {
  fail(`${(error as Error).message} (the Celesta checkout is ${checkoutVersion}, the celesta-plugin crate ${crateVersion})`);
}
const projectTypes = join(celesta, 'packages', 'cli', 'dist', 'project-types', 'tsconfig.json');
if (!existsSync(projectTypes)) fail(`${projectTypes} is missing; run pnpm install && pnpm run build:runtime in ${celesta}`);

// Each run replaces what an earlier one wrote: the same files give the same
// archives.
const registryArchive = join(out, 'registry', source.id, `${target}.zip`);
const download = join(out, 'release', `${source.cargoPackage}-${source.version}-${target}.zip`);
const plugin = join(out, 'plugin', source.id);
rmSync(plugin, { recursive: true, force: true });
mkdirSync(plugin, { recursive: true });

// The program.
const rustflags = target.startsWith('windows-') ? `${process.env.RUSTFLAGS ?? ''} -C target-feature=+crt-static`.trim() : process.env.RUSTFLAGS;
run('cargo', ['build', '--release', '--locked', '--manifest-path', join(root, 'Cargo.toml'), '--bin', source.cargoPackage], {
  cwd: root,
  env: { ...process.env, ...(rustflags !== undefined ? { RUSTFLAGS: rustflags } : {}) },
});
const program = programPath(target, source.cargoPackage);
const built = join(metadata.target_directory ?? join(root, 'target'), 'release', basename(program));
mkdirSync(dirname(join(plugin, program)), { recursive: true });
copyFileSync(built, join(plugin, program));

// The component module: its declarations, checked against Celesta's project
// types, then the module itself.
const entry = join(root, source.module);
const scratch = mkdtempSync(join(out, '.types-'));
try {
  writeFileSync(
    join(scratch, 'tsconfig.json'),
    JSON.stringify({
      extends: projectTypes,
      compilerOptions: { noEmit: false, declaration: true, emitDeclarationOnly: true, rootDir: dirname(entry), outDir: join(scratch, 'out') },
      files: [entry],
    }),
  );
  run(process.execPath, [require.resolve('typescript/bin/tsc'), '-p', join(scratch, 'tsconfig.json')]);
  cpSync(join(scratch, 'out'), join(plugin, 'js'), { recursive: true });
} finally {
  rmSync(scratch, { recursive: true, force: true });
}
if (!existsSync(join(plugin, 'js', 'index.d.ts'))) fail(`${source.module} gave no index.d.ts; name the module's entry index.ts`);
await build({
  entryPoints: [entry],
  outfile: join(plugin, 'js', 'index.js'),
  bundle: true,
  format: 'esm',
  platform: 'node',
  external: ['react', 'react/*', '@celesta.studio/*'],
  logLevel: 'warning',
});

// Licenses: plugin.json's, then every crate's the program is built from.
const licenses = join(plugin, 'licenses');
mkdirSync(licenses, { recursive: true });
for (const file of source.licenses ?? []) copyFileSync(join(root, file), join(licenses, basename(file)));
const inventory = [];
const missing = [];
for (const pkg of shippedPackages(metadata)) {
  inventory.push({ name: pkg.name, version: pkg.version, license: pkg.license ?? null, repository: pkg.repository ?? null });
  const texts = licenseTexts(dirname(pkg.manifest_path), pkg.license_file);
  if (texts.size === 0) {
    missing.push(`${pkg.name} ${pkg.version}`);
    continue;
  }
  const destination = join(licenses, 'rust', `${pkg.name}-${pkg.version}`);
  mkdirSync(destination, { recursive: true });
  for (const [name, path] of texts) copyFileSync(path, join(destination, name));
}
writeFileSync(join(licenses, 'rust-packages.json'), `${JSON.stringify(inventory, null, 2)}\n`);
if (missing.length > 0) console.log(`No license file in ${missing.length} crates, listed in rust-packages.json: ${missing.join(', ')}`);

// The manifest, and the archives.
writeFileSync(
  join(plugin, 'celesta-plugin.json'),
  manifestText(source, { targets, description: crate.description, homepage: crate.repository }),
);
// A Developer ID signature for the macOS program would go here, before the
// archives are written (Celesta's own plugins have one).
for (const [path, contentsAtRoot] of [[registryArchive, true], [download, false]] as const) {
  mkdirSync(dirname(path), { recursive: true });
  writeFileSync(path, zipPlugin(plugin, { programs: [program], contentsAtRoot }));
}
console.log(`Plugin folder: ${plugin}\nRegistry archive: ${registryArchive}\nDownload: ${download}`);
