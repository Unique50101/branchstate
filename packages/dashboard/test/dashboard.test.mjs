import { readFile } from 'node:fs/promises';
import { spawnSync } from 'node:child_process';
import { fileURLToPath } from 'node:url';
import { test } from 'node:test';
import assert from 'node:assert/strict';

test('offline build emits all embedded assets with relative-origin routes', async () => {
  const dist = new URL('../dist/', import.meta.url);
  const assets = await Promise.all(['index.html','app.js','style.css'].map(name => readFile(new URL(name,dist),'utf8')));
  assert.match(assets[0], /href="\/style\.css"/);
  assert.match(assets[0], /src="\/app\.js"/);
  assert.match(assets[0], /connect-src 'self'/);
  assert.match(assets[1], /fetch\('\/api\/v1\/status'/);
  assert.doesNotMatch(assets[1], /innerHTML|insertAdjacentHTML/);
  assert.match(assets[2], /@media\(max-width:660px\)/);
  const checked = spawnSync(process.execPath, ['--check', fileURLToPath(new URL('app.js', dist))], {encoding:'utf8'});
  assert.equal(checked.status,0,checked.stderr);
});
