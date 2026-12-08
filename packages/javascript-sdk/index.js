import { execFile } from 'node:child_process';
import { lstatSync, statSync, realpathSync } from 'node:fs';
import { extname, isAbsolute, join, relative, sep } from 'node:path';

export class BranchStateError extends Error {
  constructor(code, message, exitCode = null) {
    super(message);
    this.name = 'BranchStateError';
    this.code = code;
    this.exitCode = exitCode;
  }
}

const id = (value, label) => {
  if (typeof value !== 'string' || !/^[a-z0-9][a-z0-9_-]{0,63}$/.test(value)) {
    throw new TypeError(label + ' must contain 1–64 lowercase letters, digits, underscores, or hyphens and start with a letter or digit');
  }
  return value;
};
const absolute = (value, kind) => {
  if (typeof value !== 'string' || !isAbsolute(value)) throw new TypeError(kind + ' must be an absolute path');
  const path = realpathSync(value);
  if (!(kind === 'binary' ? statSync(path).isFile() : statSync(path).isDirectory())) {
    throw new TypeError(kind + ' must point to an existing ' + (kind === 'binary' ? 'file' : 'directory'));
  }
  return path;
};

export class BranchState {
  #binary;
  #root;
  #config;
  #timeout;

  constructor({binary, projectDir, config = 'branchstate.yml', timeoutMs = 10_000}) {
    if (typeof config !== 'string' || config.length === 0 || config.length > 512
        || !config.split('/').every(part => /^[A-Za-z0-9_][A-Za-z0-9._-]*$/.test(part))) {
      throw new TypeError('config must be a project-relative filename');
    }
    if (!Number.isInteger(timeoutMs) || timeoutMs < 100 || timeoutMs > 120_000) {
      throw new RangeError('timeoutMs must be between 100 and 120000');
    }
    this.#binary = absolute(binary, 'binary');
    if (process.platform === 'win32' && extname(this.#binary).toLowerCase() !== '.exe') {
      throw new TypeError('binary must be a BranchState .exe on Windows');
    }
    this.#root = absolute(projectDir, 'projectDir');
    this.#config = config;
    this.#timeout = timeoutMs;
  }

  #checkConfig() {
    let current = this.#root;
    for (const part of this.#config.split('/')) {
      current = join(current, part);
      try {
        const meta = lstatSync(current);
        const bound = relative(this.#root, realpathSync(current));
        if (meta.isSymbolicLink() || bound === '..' || bound.startsWith('..' + sep) || isAbsolute(bound)) {
          throw new BranchStateError('config_scope', 'The configured file must stay inside the project without symlinks.');
        }
      } catch (error) {
        if (error.code === 'ENOENT') break; // init may create a missing config.
        if (error instanceof BranchStateError) throw error;
        throw new BranchStateError('config_scope', 'Cannot validate the configured file path.');
      }
    }
  }

  #run(args, {signal} = {}) {
    try { this.#checkConfig(); } catch (error) { return Promise.reject(error); }
    const argv = ['--project-dir', this.#root, '--config', this.#config, '--json', ...args];
    return new Promise((resolve, reject) => {
      execFile(this.#binary, argv, {
        cwd: this.#root,
        timeout: this.#timeout, maxBuffer: 4 * 1024 * 1024, encoding: 'utf8',
        windowsHide: true, shell: false, signal,
      }, (err, stdout) => {
        if (err) {
          let code = 'cli_failed', msg = 'BranchState rejected the operation. Run the corresponding command locally for details.';
          if (err.name === 'AbortError') { code = 'cancelled'; msg = 'The BranchState request was cancelled.'; }
          else if (err.code === 'ERR_CHILD_PROCESS_STDIO_MAXBUFFER') { code = 'result_too_large'; msg = 'BranchState output exceeded the SDK limit.'; }
          else if (err.killed) { code = 'timeout'; msg = 'BranchState exceeded the configured timeout.'; }
          else if (typeof err.code !== 'number') { code = 'unavailable'; msg = 'Cannot start the configured BranchState executable.'; }
          reject(new BranchStateError(code, msg, typeof err.code === 'number' ? err.code : null));
        } else {
          try { resolve(JSON.parse(stdout)); }
          catch { reject(new BranchStateError('invalid_result','BranchState did not return valid JSON.')); }
        }
      });
    });
  }

  init(options) { return this.#run(['init'], options); }
  status(options) { return this.#run(['status'], options); }
  doctor(options) { return this.#run(['doctor'], options); }
  discover(options) { return this.#run(['discover','--dry-run'], options); }
  validateConfig(options) { return this.#run(['config','validate'],options); }
  listBranches(options) { return this.#run(['branch','list'], options); }
  inspectBranch(name, options) { return this.#run(['branch','inspect',id(name,'branch')],options); }
  listSnapshots(options) { return this.#run(['snapshot','list'], options); }
  inspectSnapshot(name, options) { return this.#run(['snapshot','inspect',id(name,'snapshot')],options); }
  verifySnapshot(name, options) { return this.#run(['snapshot','verify',id(name,'snapshot')],options); }
  diff(before, after, options) { return this.#run(['diff',id(before,'before'),id(after,'after')],options); }
  mergePreview(base, left, right, options) {
    return this.#run(['merge',id(base,'base'),id(left,'left'),id(right,'right'),'--dry-run'],options);
  }
  storageStatus(options) { return this.#run(['storage','status'], options); }
  gcPreview(options) { return this.#run(['storage','gc','--dry-run'], options); }
  recoveryStatus(options) { return this.#run(['recover','list'], options); }

  createSnapshot(name, {branch, allowNonAtomic = false, signal} = {}) {
    const args = ['snapshot','create','--name',id(name,'snapshot')];
    if (branch !== undefined) args.push('--branch',id(branch,'branch'));
    if (allowNonAtomic === true) args.push('--allow-nonatomic');
    return this.#run(args,{signal});
  }
  createBranch(name, {from, snapshot, allowNonAtomic = false, signal} = {}) {
    if (from !== undefined && snapshot !== undefined) throw new TypeError('provide from or snapshot, not both');
    const args = ['branch','create',id(name,'branch')];
    if (from !== undefined) args.push('--from',id(from,'from'));
    if (snapshot !== undefined) args.push('--snapshot',id(snapshot,'snapshot'));
    if (allowNonAtomic === true) args.push('--allow-nonatomic');
    return this.#run(args,{signal});
  }
  restoreToNewBranch(snapshot, name, options) {
    return this.#run(['restore',id(snapshot,'snapshot'),'--new-branch',id(name,'new branch')], options);
  }
  checkout(name, {dryRun = false, signal} = {}) {
    return this.#run(['checkout',id(name,'branch'),...(dryRun === true ? ['--dry-run'] : [])], {signal});
  }
}
