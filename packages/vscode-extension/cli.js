'use strict';

const {execFile} = require('node:child_process');
const fs = require('node:fs/promises');
const path = require('node:path');

const namePattern = /^[a-z0-9][a-z0-9_-]{0,63}$/;
function checkName(name) {
  if (typeof name !== 'string' || !namePattern.test(name)) {
    throw new Error('Use a name up to 64 characters: lowercase letters, numbers, underscores or hyphens. Start with a letter or number.');
  }
  return name;
}

function inside(root, candidate) {
  const relative = path.relative(root, candidate);
  return !relative || (!path.isAbsolute(relative) && relative !== '..' && !relative.startsWith('..' + path.sep));
}

async function executable(configured, workspaceRoots) {
  if (configured && !path.isAbsolute(configured)) {
    throw new Error('BranchState: the configured CLI path must be absolute.');
  }
  const exe = process.platform === 'win32' ? 'branchstate.exe' : 'branchstate';
  const roots = await Promise.all(workspaceRoots.map(root => fs.realpath(root).catch(() => path.resolve(root))));
  const paths = configured ? [configured] : (process.env.PATH || '').split(path.delimiter)
    .map(dir => dir.replace(/^"(.*)"$/, '$1')).filter(dir => path.isAbsolute(dir)).map(dir => path.join(dir, exe));
  for (const candidate of paths) {
    try {
      const resolved = await fs.realpath(candidate);
      if (roots.some(root => inside(root, resolved))) continue;
      if (process.platform === 'win32' && !resolved.toLowerCase().endsWith('.exe')) continue;
      if ((await fs.stat(resolved)).isFile()) return resolved;
    } catch { /* continue looking for a local CLI executable */ }
  }
  throw new Error('Install BranchState CLI separately, or point the user setting branchstate.cliPath to its absolute path outside the workspace.');
}

function argumentsFor(op, values) {
  switch (op) {
    case 'status': return ['status'];
    case 'init': return ['init'];
    case 'branchInspect': return ['branch', 'inspect', checkName(values[0])];
    case 'snapshotInspect': return ['snapshot', 'inspect', checkName(values[0])];
    case 'snapshotVerify': return ['snapshot', 'verify', checkName(values[0])];
    case 'snapshotCreate': return ['snapshot', 'create', '--name', checkName(values[0])];
    case 'checkout': return ['checkout', checkName(values[0])];
    case 'restore': return ['restore', checkName(values[0]), '--new-branch', checkName(values[1])];
    case 'diff': return ['diff', checkName(values[0]), checkName(values[1])];
    default: throw new Error('Unknown BranchState operation.');
  }
}

function runCli(binary, root, op, ...values) {
  const args = ['--project-dir', root, '--json', ...argumentsFor(op, values)];
  return new Promise((resolve, reject) => {
    execFile(binary, args, {cwd: root, shell: false, windowsHide: true, timeout: 60000, maxBuffer: 8 * 1024 * 1024}, (err, stdout, stderr) => {
      if (err) {
        const summary = stderr.split('\n')[0].replace(/[\u0000-\u001f\u007f]/g, '').slice(0, 350);
        reject(new Error(err.killed ? 'BranchState operation timed out; check status before retrying.' :
          summary || ('Unable to run BranchState CLI (' + (err.code || 'unknown error') + ').')));
        return;
      }
      try {
        resolve(JSON.parse(stdout));
      } catch {
        reject(new Error('BranchState CLI did not return valid JSON. Check the configured CLI version.'));
      }
    });
  });
}

module.exports = {checkName, executable, argumentsFor, runCli};
