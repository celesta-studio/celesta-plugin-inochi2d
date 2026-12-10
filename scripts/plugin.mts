// What scripts/package.mts builds the plugin with: reading plugin.json and
// Cargo's files, the manifest Celesta loads (celesta-plugin.json), the
// license texts of the crates the program is built from, and the ZIPs.

import { lstatSync, readdirSync, readFileSync } from 'node:fs';
import { join } from 'node:path';

import { zipSync } from 'fflate';
import type { Zippable } from 'fflate';
import semver from 'semver';

/** The Rust target each manifest target (`<os>-<arch>`) is built for. */
export const RUST_TARGETS: Readonly<Record<string, string>> = {
  'linux-x86_64': 'x86_64-unknown-linux-gnu',
  'macos-aarch64': 'aarch64-apple-darwin',
  'windows-x86_64': 'x86_64-pc-windows-msvc',
};

/** A component the desktop app offers in its Add menu, as the manifest gives it. */
export type Component = Record<string, unknown>;

/** plugin.json: the manifest's own fields, and what the build reads. */
export interface PluginSource {
  id: string;
  version: string;
  /**
   * The Celesta versions the plugin is meant for, as a Cargo version range
   * (`>=0.11.0, <1.0.0`): written into the manifest as it is.
   */
  celesta: string;
  license?: string;
  licenseRefs?: Record<string, { name: string; url?: string }>;
  /** The component module's entry, built into js/index.js. */
  module: string;
  /** The Cargo package (and binary) of the plugin's program. */
  cargoPackage: string;
  /** Files copied into licenses/. */
  licenses?: string[];
  components?: Component[];
}

const REQUIRED = ['id', 'version', 'celesta', 'module', 'cargoPackage'] as const;
const OPTIONAL = ['license', 'licenseRefs', 'licenses', 'components'] as const;

/** The manifest target of `process.platform` and `process.arch`. */
export function targetOf(platform: string, arch: string): string {
  const os = ({ darwin: 'macos', linux: 'linux', win32: 'windows' } as Record<string, string>)[platform];
  const cpu = ({ arm64: 'aarch64', x64: 'x86_64' } as Record<string, string>)[arch];
  const target = `${os}-${cpu}`;
  if (os === undefined || cpu === undefined || !(target in RUST_TARGETS)) {
    throw new Error(`The plugin is not built on ${platform} ${arch}`);
  }
  return target;
}

/**
 * plugin.json, read from `text`: refuses a key it does not know, so a
 * misspelt one is not skipped, and one without a required key.
 */
export function readPluginSource(text: string, path: string): PluginSource {
  const source: unknown = JSON.parse(text);
  if (typeof source !== 'object' || source === null || Array.isArray(source)) {
    throw new Error(`${path} is not a JSON object`);
  }
  const known: readonly string[] = [...REQUIRED, ...OPTIONAL];
  const unknown = Object.keys(source).filter((key) => !known.includes(key));
  if (unknown.length > 0) {
    throw new Error(`${path}: unknown key${unknown.length === 1 ? '' : 's'} ${unknown.join(', ')}; plugin.json may have ${known.join(', ')}`);
  }
  for (const key of REQUIRED) {
    const value = (source as Record<string, unknown>)[key];
    if (typeof value !== 'string' || value === '') throw new Error(`${path} needs ${key}, a string`);
  }
  return source as PluginSource;
}

/**
 * A Cargo version range (comparators joined by `,`; a bare version is a
 * caret requirement) as npm's semver reads ranges.
 */
function npmRange(range: string): string | null {
  if (range.trim() === '' || range.includes('||')) return null;
  const comparators = range.split(',').map((part) => part.trim());
  if (comparators.some((part) => part === '')) return null;
  return semver.validRange(comparators.map((part) => (/^\d/.test(part) ? `^${part}` : part)).join(' '));
}

/**
 * Fails unless `range` is a Cargo version range that includes each of
 * `versions`. A pre-release is in it only when a bound names a pre-release
 * of the same version, as Celesta reads ranges.
 */
export function checkRange(range: string, versions: readonly string[]): void {
  const npm = npmRange(range);
  if (npm === null) throw new Error(`plugin.json's celesta, ${JSON.stringify(range)}, is not a Cargo version range`);
  for (const version of versions) {
    if (!semver.satisfies(version, npm)) {
      throw new Error(`Celesta ${version} is outside plugin.json's celesta range ${JSON.stringify(range)}`);
    }
  }
}

/** `text` with LF line ends, as Git checks files out with CRLF on Windows. */
function lf(text: string): string {
  return text.replace(/\r\n/g, '\n');
}

/** The version in a Cargo.toml's [workspace.package] table. */
export function workspaceVersion(cargoToml: string): string {
  const table = /^\[workspace\.package\]\n([\s\S]*?)(?=^\[|(?![\s\S]))/m.exec(lf(cargoToml));
  const version = table && /^version = "([^"]+)"$/m.exec(table[1]);
  if (!version) throw new Error("The Celesta checkout's Cargo.toml has no [workspace.package] version");
  return version[1];
}

/** The version of the package `name` in a Cargo.lock. */
export function lockedVersion(cargoLock: string, name: string): string {
  const escaped = name.replace(/[.*+?^${}()|[\]\\]/g, '\\$&');
  const version = new RegExp(`^name = "${escaped}"\\nversion = "([^"]+)"$`, 'm').exec(lf(cargoLock));
  if (!version) throw new Error(`Cargo.lock has no ${name}`);
  return version[1];
}

/** The parts of `cargo metadata --format-version 1` the build reads. */
export interface CargoMetadata {
  packages: { id: string; name: string; version: string; manifest_path: string; license?: string | null; license_file?: string | null; repository?: string | null; description?: string | null }[];
  resolve: { root: string; nodes: { id: string; deps: { pkg: string; dep_kinds: { kind: string | null }[] }[] }[] };
  target_directory?: string;
}

/**
 * The packages the program is built from: what the root's normal and build
 * dependencies reach, without the root itself (its licenses are plugin.json's
 * `licenses`).
 */
export function shippedPackages(metadata: CargoMetadata): CargoMetadata['packages'] {
  const nodes = new Map(metadata.resolve.nodes.map((node) => [node.id, node]));
  const root = metadata.resolve.root;
  const reached = new Set<string>();
  const pending = [root];
  while (pending.length > 0) {
    const id = pending.pop()!;
    if (reached.has(id)) continue;
    reached.add(id);
    for (const dep of nodes.get(id)?.deps ?? []) {
      if (dep.dep_kinds.some(({ kind }) => kind !== 'dev')) pending.push(dep.pkg);
    }
  }
  reached.delete(root);
  return metadata.packages.filter(({ id }) => reached.has(id)).sort((a, b) => (a.id < b.id ? -1 : a.id > b.id ? 1 : 0));
}

const LICENSE_NAME = /^(LICENSE|COPYING|NOTICE)/i;

/**
 * A crate's license and notice files, by the name they are copied under:
 * those in its folder, the file its manifest names, and those one folder
 * down (vendored code), prefixed with that folder's name.
 */
export function licenseTexts(directory: string, licenseFile: string | null | undefined): Map<string, string> {
  const texts = new Map<string, string>();
  for (const entry of readdirSync(directory, { withFileTypes: true })) {
    if (entry.isFile() && LICENSE_NAME.test(entry.name)) texts.set(entry.name, join(directory, entry.name));
  }
  if (licenseFile) {
    const path = join(directory, licenseFile);
    texts.set(path.split(/[\\/]/).pop()!, path);
  }
  for (const folder of readdirSync(directory, { withFileTypes: true })) {
    if (!folder.isDirectory()) continue;
    for (const entry of readdirSync(join(directory, folder.name), { withFileTypes: true })) {
      if (entry.isFile() && !entry.name.endsWith('.rs') && LICENSE_NAME.test(entry.name)) {
        texts.set(`${folder.name}-${entry.name}`, join(directory, folder.name, entry.name));
      }
    }
  }
  return texts;
}

/** Where the program of `target` sits in the plugin's folder. */
export function programPath(target: string, cargoPackage: string): string {
  return `bin/${target}/${cargoPackage}${target.startsWith('windows-') ? '.exe' : ''}`;
}

/**
 * The celesta-plugin.json every archive carries: a content plugin's
 * manifest with plugin.json's range as it is, the program of each of
 * `targets`, the built module, and the `description` and `homepage` the
 * registry shows (Celesta ignores them).
 */
export function manifestText(
  source: PluginSource,
  { targets, description, homepage }: { targets: readonly string[]; description?: string | null; homepage?: string | null },
): string {
  if (homepage != null && !homepage.startsWith('https://')) {
    throw new Error(`The registry takes a homepage that starts with https://, not ${homepage}`);
  }
  const manifest = {
    id: source.id,
    version: source.version,
    protocol: 1,
    celesta: source.celesta,
    ...(source.license !== undefined ? { license: source.license } : {}),
    ...(source.licenseRefs !== undefined ? { licenseRefs: source.licenseRefs } : {}),
    executable: Object.fromEntries([...targets].sort().map((target) => [target, programPath(target, source.cargoPackage)])),
    module: 'js/index.js',
    types: 'js/index.d.ts',
    ...(source.components !== undefined ? { components: source.components } : {}),
    ...(description != null ? { description } : {}),
    ...(homepage != null ? { homepage } : {}),
  };
  return `${JSON.stringify(manifest, null, 2)}\n`;
}

/** Every file under `directory`, by its path relative to it with `/`, sorted. */
function files(directory: string, prefix = ''): string[] {
  const found: string[] = [];
  for (const entry of readdirSync(join(directory, prefix), { withFileTypes: true })) {
    const path = prefix === '' ? entry.name : `${prefix}/${entry.name}`;
    if (entry.isSymbolicLink() || lstatSync(join(directory, path)).isSymbolicLink()) {
      throw new Error(`A plugin archive must not hold a symlink: ${join(directory, path)}`);
    }
    if (entry.isDirectory()) found.push(...files(directory, path));
    else if (entry.isFile()) found.push(path);
  }
  return found.sort();
}

// A fixed time for every entry, so the same files give the same archive.
const MTIME = new Date(2000, 0, 1);

/**
 * The plugin folder as a ZIP: its contents at the root (`contentsAtRoot`,
 * the registry's layout), or the folder itself (a download). Every entry is
 * a Unix regular file, mode 0755 for the `programs` (paths relative to the
 * folder) and 0644 for the rest, without directory entries or extra fields.
 */
export function zipPlugin(directory: string, { programs, contentsAtRoot }: { programs: readonly string[]; contentsAtRoot: boolean }): Uint8Array {
  const name = directory.split(/[\\/]/).filter(Boolean).pop()!;
  const entries: Zippable = {};
  for (const path of files(directory)) {
    const mode = programs.includes(path) ? 0o100755 : 0o100644;
    entries[contentsAtRoot ? path : `${name}/${path}`] = [
      readFileSync(join(directory, path)),
      { os: 3, attrs: mode * 0x10000, mtime: MTIME },
    ];
  }
  return zipSync(entries, { level: 9 });
}
