'use strict';

const fs = require('node:fs');
const path = require('node:path');

const { version: VERSION } = require('./package.json');
const PACKAGES = Object.freeze({
  'linux-x64-gnu': 'usehid-linux-x64-gnu',
  'win32-x64-msvc': 'usehid-win32-x64-msvc',
  'darwin-x64': 'usehid-darwin-x64',
  'darwin-arm64': 'usehid-darwin-arm64',
});
const SUPPORTED_TARGETS = Object.keys(PACKAGES).join(', ');

let cachedNative;

function currentTarget() {
  if (process.platform === 'linux' && process.arch === 'x64') {
    const report = process.report && process.report.getReport();
    const glibc = report && report.header && report.header.glibcVersionRuntime;
    if (!glibc) {
      throw new Error(
        `usehid ${VERSION} does not support linux-x64-musl. ` +
          `Supported targets: ${SUPPORTED_TARGETS}. Install Node on a glibc-based Linux distribution.`,
      );
    }
    return 'linux-x64-gnu';
  }

  const target = process.platform === 'win32'
    ? `win32-${process.arch}-msvc`
    : `${process.platform}-${process.arch}`;
  if (!PACKAGES[target]) {
    throw new Error(
      `usehid ${VERSION} has no native binary for ${process.platform}-${process.arch}. ` +
        `Supported targets: ${SUPPORTED_TARGETS}.`,
    );
  }
  return target;
}

function loadNative() {
  if (cachedNative) return cachedNative;

  const target = currentTarget();
  const packageName = PACKAGES[target];
  const artifact = `usehid.${target}.node`;
  const localPackage = path.join(__dirname, 'packages', target);
  const useLocalPackage = fs.existsSync(path.join(localPackage, 'package.json'));
  const request = useLocalPackage ? localPackage : packageName;

  try {
    cachedNative = require(request);
    if (!cachedNative || typeof cachedNative.AgentHID !== 'function') {
      throw new TypeError(`The module does not export the AgentHID native class (artifact: ${artifact})`);
    }
    return cachedNative;
  } catch (error) {
    if (!useLocalPackage && isMissingPackage(error, packageName)) {
      throw new Error(
        `The usehid native package for ${target} is missing. Expected optional dependency ` +
          `${packageName}@${VERSION}. Reinstall usehid with optional dependencies enabled, or run ` +
          `\`npm install ${packageName}@${VERSION}\`.`,
        { cause: error },
      );
    }

    throw new Error(
      `Failed to load the usehid native module for ${target} from ${request}. Expected ${artifact}. ` +
        `The package may be incomplete, corrupt, or incompatible with ${process.version}. ` +
        `Reinstall ${packageName}@${VERSION}; in a source checkout, run \`npm run build\`. ` +
        `Original error: ${error.message}`,
      { cause: error },
    );
  }
}

function isMissingPackage(error, packageName) {
  return error && error.code === 'MODULE_NOT_FOUND' &&
    error.message.includes(`Cannot find module '${packageName}'`);
}

module.exports = { loadNative };
