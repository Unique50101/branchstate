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
const projectFile = (value, label) => {
  if (typeof value !== 'string' || value.length === 0 || value.length > 512
      || !value.split('/').every(part => /^[A-Za-z0-9_][A-Za-z0-9._-]*$/.test(part))) {
    throw new TypeError(label + ' must be a project-relative filename');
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
    projectFile(config,'config');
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

  #checkFile(filename, code, optional) {
    let current = this.#root;
    const message = 'The file must be a regular file inside the project without symlinks.';
    const parts = filename.split('/');
    for (const [i, part] of parts.entries()) {
      current = join(current, part);
      let meta;
      try { meta = lstatSync(current); }
      catch (error) {
        if (optional && error.code === 'ENOENT') break; // The CLI reports missing config files.
        throw new BranchStateError(code, message);
      }
      if (meta.isSymbolicLink() || (i === parts.length - 1 ? !meta.isFile() : !meta.isDirectory())) {
        throw new BranchStateError(code, message);
      }
      try {
        const bound = relative(this.#root, realpathSync(current));
        if (bound === '..' || bound.startsWith('..' + sep) || isAbsolute(bound)) {
          throw new BranchStateError(code, message);
        }
      } catch (error) {
        if (error instanceof BranchStateError) throw error;
        throw new BranchStateError(code, message);
      }
    }
  }

  #run(args, {signal} = {}, inputFile = null) {
    try {
      this.#checkFile(this.#config, 'config_scope', true);
      if (inputFile !== null) this.#checkFile(inputFile, 'input_scope', false);
    } catch (error) { return Promise.reject(error); }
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
  verifyProject(options) { return this.#run(['project','verify'], options); }
  verifyMetadataBackup(file, options) {
    const input = projectFile(file,'backup');
    return this.#run(['project','verify-metadata-backup','--input',input], options, input);
  }
  previewMetadataRestore(file, options) {
    const input = projectFile(file,'backup');
    return this.#run(['project','preview-metadata-restore','--input',input], options, input);
  }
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
  recoveryInventory(options) { return this.#run(['recover','inventory'], options); }
  rehearseMigration(snapshot, {resource, script, signal}) {
    const input = projectFile(script,'migration script');
    return this.#run(['migration','rehearse',id(snapshot,'snapshot'),'--resource',id(resource,'resource'),'--script',input], {signal}, input);
  }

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
