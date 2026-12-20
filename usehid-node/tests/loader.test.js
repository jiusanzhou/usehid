'use strict';

const assert = require('node:assert/strict');
const { spawnSync } = require('node:child_process');
const fs = require('node:fs');
const os = require('node:os');
const path = require('node:path');
const test = require('node:test');

const root = path.resolve(__dirname, '..');
const { version } = require(path.join(root, 'package.json'));

function runWithPlatform(platform, arch) {
  return spawnSync(
    process.execPath,
    [
      '-e',
      `Object.defineProperty(process, 'platform', { value: ${JSON.stringify(platform)} });` +
        `Object.defineProperty(process, 'arch', { value: ${JSON.stringify(arch)} });` +
        `const { AgentHID } = require(${JSON.stringify(root)}); new AgentHID();`,
    ],
    { encoding: 'utf8' },
  );
}

test('unsupported platforms fail clearly without trying another artifact', () => {
  const result = runWithPlatform('freebsd', 'x64');
  assert.notEqual(result.status, 0);
  assert.match(result.stderr, /no native binary for freebsd-x64/);
  assert.match(result.stderr, /linux-x64-gnu, win32-x64-msvc, darwin-x64, darwin-arm64/);
});

test('Linux musl is not allowed to load the glibc artifact', () => {
  const script = `Object.defineProperty(process, 'platform', { value: 'linux' });` +
    `Object.defineProperty(process, 'arch', { value: 'x64' });` +
    `Object.defineProperty(process, 'report', { value: undefined });` +
    `const { AgentHID } = require(${JSON.stringify(root)}); new AgentHID();`;
  const result = spawnSync(process.execPath, ['-e', script], { encoding: 'utf8' });
  assert.notEqual(result.status, 0);
  assert.match(result.stderr, /does not support linux-x64-musl/);
  assert.match(result.stderr, /glibc-based Linux/);
});

function isolatedMainPackage(t) {
  const directory = fs.mkdtempSync(path.join(os.tmpdir(), 'usehid-loader-'));
  t.after(() => fs.rmSync(directory, { recursive: true, force: true }));
  for (const filename of ['index.js', 'native-loader.js', 'package.json']) {
    fs.copyFileSync(path.join(root, filename), path.join(directory, filename));
  }
  return directory;
}

function constructIn(directory) {
  return spawnSync(
    process.execPath,
    ['-e', `const { AgentHID } = require(${JSON.stringify(directory)}); new AgentHID();`],
    { encoding: 'utf8' },
  );
}

test('a missing platform package reports the exact optional dependency to install', (t) => {
  const directory = isolatedMainPackage(t);
  const result = constructIn(directory);
  assert.notEqual(result.status, 0);
  assert.match(result.stderr, /native package .* is missing/);
  assert.match(
    result.stderr,
    new RegExp(`Expected optional dependency usehid-.*@${version.replaceAll('.', '\\.')}`),
  );
  assert.match(result.stderr, /Reinstall usehid with optional dependencies enabled/);
});

test('a broken platform package reports the artifact and original loader error', (t) => {
  const directory = isolatedMainPackage(t);
  const targets = {
    darwin: { arm64: 'darwin-arm64', x64: 'darwin-x64' },
    linux: { x64: 'linux-x64-gnu' },
    win32: { x64: 'win32-x64-msvc' },
  };
  const target = targets[process.platform]?.[process.arch];
  assert.ok(target, `unsupported test target: ${process.platform}-${process.arch}`);

  const packageName = `usehid-${target}`;
  const artifact = `usehid.${target}.node`;
  const nativePackage = path.join(directory, 'node_modules', packageName);
  fs.mkdirSync(nativePackage, { recursive: true });
  fs.writeFileSync(path.join(nativePackage, 'package.json'), JSON.stringify({
    name: packageName,
    version,
    main: 'index.js',
  }));
  fs.writeFileSync(path.join(nativePackage, 'index.js'), `module.exports = require('./${artifact}');\n`);
  fs.writeFileSync(path.join(nativePackage, artifact), 'not a native addon');

  const result = constructIn(directory);
  assert.notEqual(result.status, 0);
  assert.match(result.stderr, /Failed to load the usehid native module/);
  assert.ok(result.stderr.includes(artifact));
  assert.match(result.stderr, /Original error:/);
  assert.match(result.stderr, /may be incomplete, corrupt, or incompatible/);
});
