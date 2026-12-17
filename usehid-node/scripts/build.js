'use strict';

const path = require('node:path');
const { spawnSync } = require('node:child_process');

const root = path.resolve(__dirname, '..');
const debug = process.argv.includes('--debug');
const targetFlag = process.argv.indexOf('--target');
const target = targetFlag === -1 ? undefined : process.argv[targetFlag + 1];
const targets = {
  'aarch64-apple-darwin': 'darwin-arm64',
  'x86_64-apple-darwin': 'darwin-x64',
  'x86_64-pc-windows-msvc': 'win32-x64-msvc',
  'x86_64-unknown-linux-gnu': 'linux-x64-gnu',
};
const hostTargets = {
  darwin: { arm64: 'darwin-arm64', x64: 'darwin-x64' },
  linux: { x64: 'linux-x64-gnu' },
  win32: { x64: 'win32-x64-msvc' },
};

if (targetFlag !== -1 && !targets[target]) {
  throw new Error(`Unsupported Rust target: ${target || '(missing value)'}`);
}
const platformPackage = target ? targets[target] : hostTargets[process.platform]?.[process.arch];
if (!platformPackage) {
  throw new Error(`Unsupported build host: ${process.platform}-${process.arch}`);
}

const cli = require.resolve('@napi-rs/cli/scripts/index.js');
const args = [
  cli,
  'build',
  path.join('packages', platformPackage),
  '--platform',
  '--js',
  'false',
];
if (!debug) args.push('--release');
if (target) args.push('--target', target);

const result = spawnSync(process.execPath, args, { cwd: root, stdio: 'inherit' });
if (result.error) throw result.error;
process.exitCode = result.status === null ? 1 : result.status;
