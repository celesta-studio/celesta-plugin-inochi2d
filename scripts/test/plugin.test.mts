import { mkdirSync, mkdtempSync, rmSync, symlinkSync, utimesSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';

import { unzipSync } from 'fflate';
import { afterEach, beforeEach, describe, expect, test } from 'vitest';

import {
  checkRange,
  licenseTexts,
  lockedVersion,
  manifestText,
  readPluginSource,
  shippedPackages,
  targetOf,
  workspaceVersion,
  zipPlugin,
} from '../plugin.mts';
import type { PluginSource } from '../plugin.mts';

const TARGETS = ['linux-x86_64', 'macos-aarch64', 'windows-x86_64'];

const SOURCE: PluginSource = {
  id: 'acme.puppet',
  version: '0.0.1',
  celesta: '>=0.11.0, <1.0.0',
  license: 'MIT',
  module: 'js/src/index.ts',
  cargoPackage: 'acme-puppet',
  licenses: ['LICENSE'],
  components: [{ name: 'Puppet', src: 'model', extensions: ['inp'], aspect: 0.5 }],
};

/** Each entry's version made by (its upper byte) and Unix mode, from the central directory. */
function centralEntries(zip: Uint8Array): Map<string, { madeBy: number; mode: number; extra: number }> {
  const view = new DataView(zip.buffer, zip.byteOffset, zip.byteLength);
  let end = zip.length - 22;
  while (view.getUint32(end, true) !== 0x06054b50) end -= 1;
  const count = view.getUint16(end + 10, true);
  let at = view.getUint32(end + 16, true);
  const entries = new Map<string, { madeBy: number; mode: number; extra: number }>();
  for (let i = 0; i < count; i += 1) {
    const nameLength = view.getUint16(at + 28, true);
    const extraLength = view.getUint16(at + 30, true);
    const commentLength = view.getUint16(at + 32, true);
    const name = new TextDecoder().decode(zip.subarray(at + 46, at + 46 + nameLength));
    entries.set(name, {
      madeBy: view.getUint16(at + 4, true) >> 8,
      mode: view.getUint32(at + 38, true) >>> 16,
      extra: extraLength,
    });
    at += 46 + nameLength + extraLength + commentLength;
  }
  return entries;
}

describe('targetOf', () => {
  test('names the systems the release is built on as manifests do', () => {
    expect(targetOf('darwin', 'arm64')).toBe('macos-aarch64');
    expect(targetOf('linux', 'x64')).toBe('linux-x86_64');
    expect(targetOf('win32', 'x64')).toBe('windows-x86_64');
  });

  test('refuses a system it does not build for', () => {
    expect(() => targetOf('freebsd', 'x64')).toThrow(/freebsd/);
    expect(() => targetOf('linux', 'arm64')).toThrow(/linux arm64/);
  });
});

describe('readPluginSource', () => {
  test('reads plugin.json', () => {
    expect(readPluginSource(JSON.stringify(SOURCE), 'plugin.json')).toEqual(SOURCE);
  });

  test('refuses a key it does not know, so a misspelt one is not skipped', () => {
    expect(() => readPluginSource(JSON.stringify({ ...SOURCE, celsta: '>=0.11.0' }), 'plugin.json')).toThrow(/celsta/);
  });

  test("refuses an id Celesta would not load, which would also name a folder outside dist's", () => {
    for (const id of ['..', 'Acme.puppet', '.acme', 'builtin', 'acme/puppet']) {
      expect(() => readPluginSource(JSON.stringify({ ...SOURCE, id }), 'plugin.json')).toThrow(/id/);
    }
  });

  test('refuses a license that is not an SPDX expression, and LicenseRef- entries that do not match it', () => {
    expect(() => readPluginSource(JSON.stringify({ ...SOURCE, license: 'MIT  OR Apache-2.0' }), 'plugin.json')).toThrow(/SPDX/);
    expect(() => readPluginSource(JSON.stringify({ ...SOURCE, license: 'LicenseRef-Acme' }), 'plugin.json')).toThrow(/LicenseRef-Acme/);
    expect(() =>
      readPluginSource(JSON.stringify({ ...SOURCE, licenseRefs: { 'LicenseRef-Acme': { name: 'Acme' } } }), 'plugin.json'),
    ).toThrow(/LicenseRef-Acme/);
    const named = { ...SOURCE, license: 'MIT OR LicenseRef-Acme', licenseRefs: { 'LicenseRef-Acme': { name: 'Acme', url: 'https://acme.example' } } };
    expect(readPluginSource(JSON.stringify(named), 'plugin.json')).toEqual(named);
  });

  test('refuses components and licenses that are not lists of the right things', () => {
    expect(() => readPluginSource(JSON.stringify({ ...SOURCE, components: { name: 'Puppet' } }), 'plugin.json')).toThrow(/components/);
    expect(() => readPluginSource(JSON.stringify({ ...SOURCE, components: ['Puppet'] }), 'plugin.json')).toThrow(/components/);
    expect(() => readPluginSource(JSON.stringify({ ...SOURCE, licenses: 'LICENSE' }), 'plugin.json')).toThrow(/licenses/);
  });

  test('refuses a plugin.json without the Celesta range or the program', () => {
    const { celesta: _celesta, ...withoutRange } = SOURCE;
    expect(() => readPluginSource(JSON.stringify(withoutRange), 'plugin.json')).toThrow(/celesta/);
    const { cargoPackage: _cargoPackage, ...withoutProgram } = SOURCE;
    expect(() => readPluginSource(JSON.stringify(withoutProgram), 'plugin.json')).toThrow(/cargoPackage/);
  });
});

describe('checkRange', () => {
  test('accepts versions the range includes', () => {
    checkRange('>=0.11.0, <1.0.0', ['0.11.0', '0.12.3']);
    checkRange('0.11', ['0.11.4']);
  });

  test('refuses a version outside the range, naming both', () => {
    expect(() => checkRange('>=0.12.1, <1.0.0', ['0.12.0'])).toThrow(/0\.12\.0.*>=0\.12\.1, <1\.0\.0/);
  });

  test('refuses a range Cargo would not read, though npm would', () => {
    for (const range of ['>=0.11.0 <1.0.0', 'v0.11.0', '~>0.11', '>=0.11.0, <1.0.0 ||', '0.11 || 0.12', '', '>=0.11.0,', '>=01.0.0']) {
      expect(() => checkRange(range, ['0.11.0']), range).toThrow(/range/);
    }
  });

  test('reads the comparators Cargo reads', () => {
    checkRange('>= 0.11.0, < 1.0.0', ['0.11.0']);
    checkRange('=0.11.0', ['0.11.0']);
    checkRange('~0.11', ['0.11.9']);
    checkRange('0.*', ['0.11.0']);
    checkRange('*', ['0.11.0']);
  });

  test('keeps a pre-release out unless a bound names its version, as Celesta does', () => {
    expect(() => checkRange('>=0.11.0, <1.0.0', ['0.12.0-rc.1'])).toThrow(/0\.12\.0-rc\.1/);
    checkRange('>=0.12.0-rc.1, <1.0.0', ['0.12.0-rc.1']);
  });
});

describe('Cargo files', () => {
  test('reads the workspace version', () => {
    const text = '[workspace]\nmembers = []\n\n[workspace.package]\nedition = "2024"\nversion = "0.11.0"\n\n[workspace.dependencies]\nversion = "9"\n';
    expect(workspaceVersion(text)).toBe('0.11.0');
    expect(() => workspaceVersion('[package]\nversion = "1.0.0"\n')).toThrow(/workspace\.package/);
  });

  test('reads a locked crate version', () => {
    const text =
      '[[package]]\nname = "celesta-plugin-inochi2d"\nversion = "0.0.1"\n\n' +
      '[[package]]\nname = "celesta-plugin"\nversion = "0.11.2"\nsource = "registry+https://github.com/rust-lang/crates.io-index"\n';
    expect(lockedVersion(text, 'celesta-plugin')).toBe('0.11.2');
    expect(() => lockedVersion(text, 'glam')).toThrow(/glam/);
  });

  test('reads files with CRLF line ends, as a Windows checkout has them', () => {
    expect(workspaceVersion('[workspace]\r\n\r\n[workspace.package]\r\nversion = "0.11.0"\r\n')).toBe('0.11.0');
    expect(lockedVersion('[[package]]\r\nname = "celesta-plugin"\r\nversion = "0.11.2"\r\n', 'celesta-plugin')).toBe('0.11.2');
  });

  test('lists the packages the program is built from, without the root and dev-only ones', () => {
    const metadata = {
      packages: ['root', 'a', 'b', 'dev', 'build'].map((id) => ({ id, name: id, version: '1.0.0', manifest_path: `/${id}/Cargo.toml` })),
      resolve: {
        root: 'root',
        nodes: [
          {
            id: 'root',
            deps: [
              { pkg: 'a', dep_kinds: [{ kind: null }] },
              { pkg: 'dev', dep_kinds: [{ kind: 'dev' }] },
            ],
          },
          { id: 'a', deps: [{ pkg: 'b', dep_kinds: [{ kind: null }] }, { pkg: 'build', dep_kinds: [{ kind: 'build' }] }] },
          { id: 'b', deps: [] },
          { id: 'dev', deps: [] },
          { id: 'build', deps: [] },
        ],
      },
    };
    expect(shippedPackages(metadata).map(({ id }) => id)).toEqual(['a', 'b', 'build']);
  });
});

describe('manifestText', () => {
  const text = manifestText(SOURCE, {
    targets: TARGETS,
    description: 'Draws puppets.',
    homepage: 'https://example.com/plugin',
  });
  const manifest = JSON.parse(text);

  test('gives the range plugin.json gives, as it is', () => {
    expect(manifest.celesta).toBe('>=0.11.0, <1.0.0');
  });

  test('names the program of every target', () => {
    expect(manifest.executable).toEqual({
      'linux-x86_64': 'bin/linux-x86_64/acme-puppet',
      'macos-aarch64': 'bin/macos-aarch64/acme-puppet',
      'windows-x86_64': 'bin/windows-x86_64/acme-puppet.exe',
    });
  });

  test("is a content plugin's manifest with the module the build writes and the registry's fields", () => {
    expect(Object.keys(manifest)).toEqual([
      'id',
      'version',
      'protocol',
      'celesta',
      'license',
      'executable',
      'module',
      'types',
      'components',
      'description',
      'homepage',
    ]);
    expect(manifest).toMatchObject({ protocol: 1, module: 'js/index.js', types: 'js/index.d.ts', components: SOURCE.components });
  });

  test('is the same text for every order of the targets, ending in a line feed', () => {
    const reordered = manifestText(SOURCE, { targets: [...TARGETS].reverse(), description: 'Draws puppets.', homepage: 'https://example.com/plugin' });
    expect(reordered).toBe(text);
    expect(text.endsWith('}\n')).toBe(true);
  });

  test('refuses a homepage the registry would refuse', () => {
    expect(() => manifestText(SOURCE, { targets: TARGETS, homepage: 'http://example.com' })).toThrow(/https/);
  });
});

describe('zipPlugin', () => {
  let root: string;
  let plugin: string;

  beforeEach(() => {
    root = mkdtempSync(join(tmpdir(), 'zip-plugin-'));
    plugin = join(root, 'acme.puppet');
    mkdirSync(join(plugin, 'bin', 'macos-aarch64'), { recursive: true });
    writeFileSync(join(plugin, 'celesta-plugin.json'), '{}\n');
    writeFileSync(join(plugin, 'bin', 'macos-aarch64', 'acme-puppet'), 'program');
  });

  afterEach(() => rmSync(root, { recursive: true, force: true }));

  const programs = ['bin/macos-aarch64/acme-puppet'];

  test("puts the folder's contents at the root for the registry", () => {
    const zip = zipPlugin(plugin, { programs, contentsAtRoot: true });
    expect(Object.keys(unzipSync(zip))).toEqual(['bin/macos-aarch64/acme-puppet', 'celesta-plugin.json']);
  });

  test('puts the folder at the root for a download', () => {
    const zip = zipPlugin(plugin, { programs, contentsAtRoot: false });
    expect(Object.keys(unzipSync(zip))).toEqual(['acme.puppet/bin/macos-aarch64/acme-puppet', 'acme.puppet/celesta-plugin.json']);
  });

  test('marks every entry as a Unix regular file, the program executable, with no extra fields', () => {
    const entries = centralEntries(zipPlugin(plugin, { programs, contentsAtRoot: true }));
    expect(entries.get('bin/macos-aarch64/acme-puppet')).toEqual({ madeBy: 3, mode: 0o100755, extra: 0 });
    expect(entries.get('celesta-plugin.json')).toEqual({ madeBy: 3, mode: 0o100644, extra: 0 });
  });

  test('gives the same bytes for the same files, whenever they were written', () => {
    const first = zipPlugin(plugin, { programs, contentsAtRoot: true });
    utimesSync(join(plugin, 'celesta-plugin.json'), new Date(2020, 5, 1), new Date(2020, 5, 1));
    expect(zipPlugin(plugin, { programs, contentsAtRoot: true })).toEqual(first);
    // Each local header's DOS time and date: 2000-01-01 00:00.
    const view = new DataView(first.buffer, first.byteOffset, first.byteLength);
    expect(view.getUint32(0, true)).toBe(0x04034b50);
    expect(view.getUint16(10, true)).toBe(0);
    expect(view.getUint16(12, true)).toBe(((2000 - 1980) << 9) | (1 << 5) | 1);
  });

  test('refuses a symlink', () => {
    symlinkSync('celesta-plugin.json', join(plugin, 'link.json'));
    expect(() => zipPlugin(plugin, { programs, contentsAtRoot: true })).toThrow(/symlink/);
  });
});

describe('licenseTexts', () => {
  test('finds license files, those one folder down, and the file the package names', () => {
    const crate = mkdtempSync(join(tmpdir(), 'crate-'));
    try {
      writeFileSync(join(crate, 'LICENSE-MIT'), 'mit');
      writeFileSync(join(crate, 'COPYING'), 'copying');
      writeFileSync(join(crate, 'README.md'), 'readme');
      writeFileSync(join(crate, 'terms.txt'), 'terms');
      mkdirSync(join(crate, 'vendor'));
      writeFileSync(join(crate, 'vendor', 'NOTICE'), 'notice');
      mkdirSync(join(crate, 'src'));
      writeFileSync(join(crate, 'src', 'license.rs'), '// code');
      expect([...licenseTexts(crate, 'terms.txt').keys()].sort()).toEqual(['COPYING', 'LICENSE-MIT', 'terms.txt', 'vendor-NOTICE']);
    } finally {
      rmSync(crate, { recursive: true, force: true });
    }
  });

  test('follows a symlinked license file, as a crate may link one from its workspace', () => {
    const crate = mkdtempSync(join(tmpdir(), 'crate-'));
    try {
      writeFileSync(join(crate, 'workspace-license'), 'mit');
      symlinkSync('workspace-license', join(crate, 'LICENSE'));
      expect([...licenseTexts(crate, undefined).keys()]).toEqual(['LICENSE']);
    } finally {
      rmSync(crate, { recursive: true, force: true });
    }
  });
});
