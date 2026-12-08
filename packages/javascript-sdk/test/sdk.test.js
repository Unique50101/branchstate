import {execFileSync} from 'node:child_process';
import {mkdir, mkdtemp, readFile, rm, symlink, writeFile} from 'node:fs/promises';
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
  assert.throws(()=>sdk.verifyMetadataBackup('../foreign.sqlite3'), /project-relative/);
  assert.throws(()=>sdk.previewMetadataRestore('C:/foreign.sqlite3'), /project-relative/);
  assert.throws(()=>sdk.rehearseMigration('base',{resource:'db',script:'scripts//broken.sql'}), /project-relative/);
});

test('recovery input paths reject even in-project symlinks before the CLI starts', {skip:process.platform==='win32'}, async t => {
  const dir = await mkdtemp(join(tmpdir(),'branchstate-js-input-'));
  t.after(()=>rm(dir,{recursive:true,force:true}));
  await mkdir(join(dir,'real'));
  await writeFile(join(dir,'real','file.sql'),'select 1;');
  await symlink('real',join(dir,'alias'));
  const sdk = new BranchState({binary:process.execPath,projectDir:dir});
  await assert.rejects(sdk.rehearseMigration('base',{resource:'db',script:'alias/file.sql'}), {code:'input_scope'});
  await assert.rejects(sdk.previewMetadataRestore('real'), {code:'input_scope'});
  await assert.rejects(sdk.verifyMetadataBackup('missing.sqlite3'), {code:'input_scope'});
});

test('config symlink is rejected before entrypoint runs', {skip:process.platform==='win32'}, async t => {
  const dir = await mkdtemp(join(tmpdir(),'branchstate-js-scope-'));
  t.after(()=>rm(dir,{recursive:true,force:true}));
  await writeFile(join(dir,'primary.json'),'{}');
  await symlink('primary.json',join(dir,'branchstate.yml'));
  const sdk = new BranchState({binary:process.execPath,projectDir:dir});
  await assert.rejects(sdk.status(),{name:'BranchStateError',code:'config_scope'});
});

test('real CLI recovery review and migration rehearsal expose no SQL or source changes', {skip:!process.env.BRANCHSTATE_TEST_BINARY}, async t => {
  const dir = await mkdtemp(join(tmpdir(),'branchstate-js-recovery-'));
  t.after(()=>rm(dir,{recursive:true,force:true}));
  const {DatabaseSync} = await import('node:sqlite');
  const binary = process.env.BRANCHSTATE_TEST_BINARY;
  const file = join(dir,'demo.db');
  const db = new DatabaseSync(file);
  db.exec('create table messages(body text); insert into messages values (\'base\');');
  db.close();
  const before = await readFile(file);
  await writeFile(join(dir,'branchstate.yml'),JSON.stringify({version:1,project:{name:'sdk-recovery',environment:'development'},resources:{db:{adapter:'sqlite',path:'demo.db'}}}));
  const sdk = new BranchState({binary,projectDir:dir});
  await sdk.init();
  await sdk.createSnapshot('base');
  await sdk.createBranch('copy',{snapshot:'base'});
  execFileSync(binary,['--project-dir',dir,'project','backup-metadata','--output','backup.sqlite3']);
  assert.equal((await sdk.verifyProject()).verified,true);
  assert.equal((await sdk.verifyMetadataBackup('backup.sqlite3')).restored,false);
  assert.deepEqual((await sdk.previewMetadataRestore('backup.sqlite3')).branches.only_in_live,[]);
  assert.equal((await sdk.recoveryInventory()).owned_directories_present,1);
  await mkdir(join(dir,'migrations'));
  await writeFile(join(dir,'migrations','change.sql'),"alter table messages add column extra text default 'private-synthetic-value';");
  const result = await sdk.rehearseMigration('base',{resource:'db',script:'migrations/change.sql'});
  assert.equal(result.rolled_back,true);
  assert.deepEqual(result.schema_changes.map(x=>x.name),['messages']);
  assert.equal(JSON.stringify(result).includes('private-synthetic-value'),false);
  assert.deepEqual(await readFile(file),before);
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
