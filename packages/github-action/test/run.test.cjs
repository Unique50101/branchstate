'use strict';
const assert = require('node:assert/strict');
const fs = require('node:fs');
const os = require('node:os');
const path = require('node:path');
const { execFileSync } = require('node:child_process');
const { test } = require('node:test');
const { run } = require('../main.cjs');

test('validates and verifies real CLI state and refuses paths outside the workspace', () => {
  const root=fs.mkdtempSync(path.join(os.tmpdir(),'bs-action-'));
  try {
    const name=process.platform==='win32'?'branchstate.exe':'branchstate';
    const source=process.env.BRANCHSTATE_BIN || path.resolve('target/debug',name);
    const dest=path.join(root,name);
    fs.copyFileSync(source,dest);
    fs.chmodSync(dest,0o755);
    fs.mkdirSync(path.join(root,'uploads'));
    fs.writeFileSync(path.join(root,'uploads','demo.txt'),'demo');
    fs.writeFileSync(path.join(root,'branchstate.yml'),'version: 1\nproject: {name: action-demo, environment: development}\nresources:\n  files: {adapter: local-files, path: uploads}\n');
    const env={...process.env,GITHUB_WORKSPACE:root,INPUT_BINARY:name,'INPUT_PROJECT-DIR':'.',GITHUB_OUTPUT:path.join(root,'output.txt')};
    assert.equal(run({...env,INPUT_COMMAND:'validate'}),'BranchState validate: passed');
    execFileSync(dest,['init'],{cwd:root});
    execFileSync(dest,['snapshot','create','--name','demo'],{cwd:root});
    assert.equal(run({...env,INPUT_COMMAND:'verify',INPUT_SNAPSHOT:'demo'}),'BranchState verify: passed');
    assert.match(fs.readFileSync(env.GITHUB_OUTPUT,'utf8'),/^validated=true/m);
    assert.throws(()=>run({...env,INPUT_COMMAND:'verify',INPUT_SNAPSHOT:'demo; arbitrary'}),/Invalid snapshot/);
    assert.throws(()=>run({...env,INPUT_BINARY:'..'}),/escapes/);
  } finally { fs.rmSync(root,{recursive:true,force:true}); }
});
