import {execFileSync} from 'node:child_process';
import {mkdir, mkdtemp, rm, symlink, writeFile} from 'node:fs/promises';
import {tmpdir} from 'node:os';
import {join} from 'node:path';
import {test} from 'node:test';
import assert from 'node:assert/strict';
import {BranchState, BranchStateError} from '../index.js';

test('paths and ids are checked before invoking a command', () => {
  assert.throws(()=>new BranchState({binary:'branchstate',projectDir:tmpdir()}),/absolute/);
  assert.throws(()=>new BranchState({binary:process.execPath,projectDir:tmpdir(),config:'../unrelated.yml'}),/relative/);
  const sdk = new BranchState({binary:process.execPath,projectDir:tmpdir()});
  assert.throws(()=>sdk.inspectBranch('not an id'), TypeError);
  assert.throws(()=>sdk.createBranch('scope',{from:'main',snapshot:'baseline'}), /not both/);
});

test('config symlink is rejected before entrypoint runs', {skip:process.platform==='win32'}, async t => {
  const dir = await mkdtemp(join(tmpdir(),'branchstate-js-scope-'));
  t.after(()=>rm(dir,{recursive:true,force:true}));
  await writeFile(join(dir,'primary.json'),'{}');
  await symlink('primary.json',join(dir,'branchstate.yml'));
  const sdk = new BranchState({binary:process.execPath,projectDir:dir});
  await assert.rejects(sdk.status(),{name:'BranchStateError',code:'config_scope'});
});

test('real CLI snapshot, comparison, restore, branch, and checkout', {skip:!process.env.BRANCHSTATE_TEST_BINARY}, async t => {
  const dir = await mkdtemp(join(tmpdir(),'branchstate-js-test-'));
  t.after(()=>rm(dir,{recursive:true,force:true}));
  const binary = process.env.BRANCHSTATE_TEST_BINARY;
  const sdk = new BranchState({binary,projectDir:dir});
  await mkdir(join(dir,'uploads'));
  const file = join(dir,'uploads','note.txt');
  await writeFile(file,'before\n');
  await writeFile(join(dir,'branchstate.yml'),JSON.stringify({version:1,project:{name:'js-test',environment:'development'},resources:{uploads:{adapter:'local-files',path:'uploads'}}}));
  assert.equal((await sdk.validateConfig()).valid,true);
  assert.equal((await sdk.discover()).connected,false);
  await sdk.init();
  await sdk.createSnapshot('before');
  const verified = await sdk.verifySnapshot('before');
  assert.equal(verified.verified,true);
  await sdk.createBranch('lab',{snapshot:'before'});
  await sdk.restoreToNewBranch('before','restore-lab');
  await writeFile(file,'after\n');
  const check = await sdk.checkout('lab',{dryRun:true});
  assert.equal(check.preview,true);
  assert.equal((await sdk.status()).active,'main');
  await sdk.createSnapshot('after');
  assert.notDeepEqual(await sdk.diff('before','after'),await sdk.diff('before','before'));
  const preview = await sdk.mergePreview('before','after','before');
  assert.equal(preview.preview,true);
  await sdk.checkout('lab');
  assert.equal((await sdk.status()).active,'lab');
  assert.deepEqual((await sdk.listBranches()).map(b=>b.name),['main','lab','restore-lab']);
  assert.equal((await sdk.storageStatus()).objects,2);
  await assert.rejects(sdk.inspectBranch('unregistered'), error => error instanceof BranchStateError && error.exitCode === 1);
  assert.deepEqual(await sdk.status(), JSON.parse(execFileSync(binary,
      ['--project-dir',dir,'--json','status'],{encoding:'utf8'})));
});
