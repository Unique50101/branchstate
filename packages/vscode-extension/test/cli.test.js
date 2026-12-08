'use strict';

const assert = require('node:assert/strict');
const fs = require('node:fs/promises');
const os = require('node:os');
const path = require('node:path');
const test = require('node:test');
const {checkName, executable, argumentsFor, runCli} = require('../cli');

test('operations construct fixed argument vectors and reject unsafe names', () => {
  assert.deepEqual(argumentsFor('restore', ['s0', 'branch_2']), ['restore', 's0', '--new-branch', 'branch_2']);
  assert.deepEqual(argumentsFor('snapshotCreate', ['s0']), ['snapshot', 'create', '--name', 's0']);
  assert.equal(checkName('a'.repeat(64)).length, 64);
  for (const name of ['--yes', '../main', 'a;whoami', 'A', 'x\n', 'a'.repeat(65)]) {
    assert.throws(() => checkName(name));
  }
  assert.throws(() => argumentsFor('delete', ['s0']));
});

test('CLI is absolute, outside workspace and not a shell wrapper', async t => {
  const root = await fs.mkdtemp(path.join(os.tmpdir(), 'branchstate-resolver-'));
  t.after(() => fs.rm(root, {recursive: true, force: true}));
  await assert.rejects(executable('tools/branchstate', [root]), /must be absolute/);
  const fake = path.join(root, 'branchstate.exe');
  await fs.writeFile(fake, 'fixture');
  await assert.rejects(executable(fake, [root]), /outside the workspace/);
  await assert.rejects(executable(path.join(root, 'missing'), [root]), /outside the workspace/);
});

const binary = process.env.BRANCHSTATE_TEST_CLI;
test('real CLI initializes, snapshots, compares, verifies and restores with no source changes', {skip: !binary}, async t => {
  const root = await fs.mkdtemp(path.join(os.tmpdir(), 'branchstate test with spaces-'));
  t.after(() => fs.rm(root, {recursive: true, force: true}));
  await fs.mkdir(path.join(root, 'uploads'));
  const file = path.join(root, 'uploads', 'note.txt');
  await fs.writeFile(file, 'before');
  await fs.writeFile(path.join(root, 'branchstate.yml'), 'version: 1\nproject:\n  name: extension-test\n  environment: development\nresources:\n  uploads:\n    adapter: local-files\n    path: uploads\n');
  const cli = (...args) => runCli(binary, root, ...args);
  await cli('init');
  assert.equal((await cli('status')).active, 'main');
  await cli('snapshotCreate', 'before');
  await fs.writeFile(file, 'after');
  await cli('snapshotCreate', 'after');
  assert.equal((await cli('diff', 'before', 'after')).changes.length, 1);
  await cli('snapshotVerify', 'before');
  await cli('restore', 'before', 'recovered');
  await cli('checkout', 'recovered');
  const recovered = (await cli('branchInspect', 'recovered')).resources.uploads;
  assert.equal(await fs.readFile(path.join(recovered, 'note.txt'), 'utf8'), 'before');
  assert.equal(await fs.readFile(file, 'utf8'), 'after');
  assert.equal((await cli('status')).active, 'recovered');
});
