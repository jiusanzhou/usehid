'use strict';

const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const test = require('node:test');

const { AgentHID } = require('..');
const contract = require('../../fixtures/agent/v1/contract.json');

function requestJson(input) {
  return typeof input === 'string' ? input : JSON.stringify(input);
}

test('the main JavaScript module has a narrow API and no eager native load', () => {
  assert.deepEqual(Object.keys(require('..')), ['AgentHID']);
  assert.equal(
    Object.keys(require.cache).some((filename) => filename.endsWith('.node')),
    false,
    'requiring usehid must not load a native addon',
  );
});

test('the actual platform native artifact exists', () => {
  const targets = {
    darwin: { arm64: 'darwin-arm64', x64: 'darwin-x64' },
    linux: { x64: 'linux-x64-gnu' },
    win32: { x64: 'win32-x64-msvc' },
  };
  const target = targets[process.platform]?.[process.arch];
  assert.ok(target, `unsupported test target: ${process.platform}-${process.arch}`);
  const artifact = path.join(__dirname, '..', 'packages', target, `usehid.${target}.node`);
  assert.equal(fs.existsSync(artifact), true, `missing native artifact: ${artifact}`);
  assert.equal(fs.statSync(artifact).size > 0, true);
});

test('Agent v1 shared contract', async (t) => {
  assert.ok(contract.cases.length > 0);

  for (const fixture of contract.cases) {
    await t.test(fixture.name, (t) => {
      const agent = new AgentHID();
      t.after(() => agent.close());

      const json = agent.executeJson(requestJson(fixture.input));
      assert.equal(typeof json, 'string');
      const result = JSON.parse(json);
      assert.equal(result.success, fixture.success);
      assert.equal(result.error, fixture.error);

      if (fixture.success) {
        assert.equal(result.message, undefined);
        assert.equal(Object.hasOwn(result, 'error'), true);
      } else {
        assert.equal(typeof result.message, 'string');
        assert.ok(result.message.length > 0);
      }
      for (const [field, expected] of Object.entries(fixture.fields ?? {})) {
        assert.deepEqual(result[field], expected);
      }
    });
  }
});

test('close is idempotent and executeJson after close throws a clear Error', () => {
  const agent = new AgentHID();
  assert.ok(agent instanceof AgentHID);
  assert.equal(agent.close(), undefined);
  assert.equal(agent.close(), undefined);

  for (let attempt = 0; attempt < 2; attempt += 1) {
    assert.throws(
      () => agent.executeJson('{"action":"failsafe_status"}'),
      (error) => {
        assert.ok(error instanceof Error);
        assert.match(error.message, /AgentHID is closed/);
        assert.match(error.message, /create a new instance/);
        return true;
      },
    );
  }
});
