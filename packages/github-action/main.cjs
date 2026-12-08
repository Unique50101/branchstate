'use strict';

const fs = require('node:fs');
const path = require('node:path');
const { spawnSync } = require('node:child_process');

function inRepo(root, supplied, field) {
  if (!supplied || path.isAbsolute(supplied)) throw new Error(field + ' must be relative to the workflow workspace');
  const resolved = fs.realpathSync(path.resolve(root, supplied));
  const relative = path.relative(root, resolved);
  if (relative === '..' || relative.startsWith('..' + path.sep) || path.isAbsolute(relative)) {
    throw new Error(field + ' escapes the workflow workspace');
  }
  return resolved;
}

function input(env, name) { return (env['INPUT_' + name.toUpperCase()] || '').trim(); }

function run(env = process.env) {
  const root = fs.realpathSync(env.GITHUB_WORKSPACE || '.');
  const program = inRepo(root, input(env, 'binary'), 'binary');
  const project = inRepo(root, input(env, 'project-dir') || '.', 'project-dir');
  if (!fs.statSync(program).isFile() || !fs.statSync(project).isDirectory()) {
    throw new Error('Expected a CLI executable and a project directory');
  }
  const mode = input(env, 'command') || 'validate';
  let operation;
  switch (mode) {
    case 'validate': operation = ['config', 'validate']; break;
    case 'status': operation = ['status']; break;
    case 'verify': {
      const snapshot = input(env, 'snapshot');
      if (!/^[a-z0-9][a-z0-9_-]{0,63}$/.test(snapshot)) throw new Error('Invalid snapshot name');
      operation = ['snapshot', 'verify', snapshot];
      break;
    }
    default: throw new Error('Unsupported command');
  }
  // The checked-in configure/verify actions don't need workflow tokens or environment secrets.
  const allowed = new Set(['PATH','HOME','USERPROFILE','SYSTEMROOT','WINDIR','TMP','TEMP','TMPDIR','LANG','LC_ALL']);
  const childEnv = Object.fromEntries(Object.entries(env).filter(([key]) => allowed.has(key.toUpperCase())));
  const call = spawnSync(program, ['--project-dir', project, '--json', ...operation], {
    cwd: root, encoding: 'utf8', shell: false, timeout: 120_000, maxBuffer: 8 * 1024 * 1024, env: childEnv
  });
  if (call.error || call.status !== 0) throw new Error('BranchState did not complete the requested check');
  const data = JSON.parse(call.stdout);
  if (mode === 'verify' && data.verified !== true) throw new Error('BranchState did not verify this snapshot');
  if (mode === 'validate' && data.valid !== true) throw new Error('BranchState did not validate this configuration');
  const line = 'BranchState ' + mode + ': passed';
  if (env.GITHUB_OUTPUT) fs.appendFileSync(env.GITHUB_OUTPUT, 'validated=true\n');
  if (env.GITHUB_STEP_SUMMARY) fs.appendFileSync(env.GITHUB_STEP_SUMMARY, '### ' + line + '\n');
  return line;
}

module.exports = { run };
if (require.main === module) {
  try { console.log(run()); }
  catch (error) {
    // Avoid workflow command injection and raw path/record disclosure from child output.
    const reason = error instanceof Error ? error.message.replace(/[^a-zA-Z0-9 .-]/g, ' ').slice(0, 120) : 'Unknown error';
    console.error('BranchState workflow check failed: ' + reason);
    process.exitCode = 1;
  }
}
