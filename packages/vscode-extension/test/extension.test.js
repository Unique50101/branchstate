'use strict';

const assert = require('node:assert/strict');
const {execFile} = require('node:child_process');
const fs = require('node:fs/promises');
const Module = require('node:module');
const os = require('node:os');
const path = require('node:path');
const test = require('node:test');
const {promisify} = require('node:util');

const binary = process.env.BRANCHSTATE_TEST_CLI;
test('VS Code API harness renders CLI state, blocks restricted workspace and respects cancellation', {skip: !binary}, async t => {
  const root = await fs.mkdtemp(path.join(os.tmpdir(), 'branchstate-vscode-ui-'));
  t.after(() => fs.rm(root, {recursive: true, force: true}));
  await fs.mkdir(path.join(root, 'uploads'));
  await fs.writeFile(path.join(root, 'uploads', 'sample.txt'), 'local sample');
  await fs.writeFile(path.join(root, 'branchstate.yml'), 'version: 1\nproject:\n  name: extension-ui-test\n  environment: development\nresources:\n  uploads:\n    adapter: local-files\n    path: uploads\n');
  await promisify(execFile)(binary, ['--project-dir', root, '--json', 'init']);
  await promisify(execFile)(binary, ['--project-dir', root, '--json', 'snapshot', 'create', '--name', 'base']);
  const uri = {scheme: 'file', fsPath: root, toString: () => 'file:' + root};
  const commands = {};
  const errors = [];
  let provider;
  let confirmation = false;
  let opened;
  const mock = {
    EventEmitter: class { event() {} fire() {} dispose() {} },
    TreeItem: class { constructor(label, state) { this.label = label; this.collapsibleState = state; } },
    ThemeIcon: class { constructor(id) { this.id = id; } },
    TreeItemCollapsibleState: {None: 0, Collapsed: 1, Expanded: 2},
    Uri: {joinPath(uri, name) { return {fsPath: path.join(uri.fsPath, name)}; }},
    commands: {registerCommand(id, fn) { commands[id] = fn; return {dispose() {}}; }},
    workspace: {
      workspaceFolders: [{uri, name: 'sample'}], isTrusted: true,
      fs: {stat: uri => fs.stat(uri.fsPath)},
      getConfiguration: () => ({inspect: () => ({globalValue: binary, workspaceValue: '/malicious'})}),
      onDidChangeWorkspaceFolders() {}, onDidChangeConfiguration() {}, onDidGrantWorkspaceTrust() {},
      openTextDocument: async document => { opened = document; return document; }
    },
    window: {
      registerTreeDataProvider(id, value) { assert.equal(id, 'branchstate.state'); provider = value; },
      showInputBox: async () => 'new-snapshot',
      showWarningMessage: async (_title, options, action) => {
        assert.equal(options.modal, true);
        return confirmation ? action : undefined;
      },
      showTextDocument: async () => {},
      showErrorMessage: msg => errors.push(msg)
    }
  };
  const load = Module._load;
  try {
    Module._load = function (name, ...rest) {return name === 'vscode' ? mock : load.call(this, name, ...rest);};
    require('../extension').activate({subscriptions: []});
  } finally { Module._load = load; }
  const [project] = await provider.getChildren();
  assert.equal(provider.getTreeItem(project).label, 'sample');
  const entries = await provider.getChildren(project);
  assert.equal(entries[0].description, 'main');
  const [snapshot] = await provider.getChildren(entries.find(e => e.label === 'Snapshots'));
  assert.equal(snapshot.label, 'base');
  await commands['branchstate.verify'](snapshot);
  assert.equal(opened.language, 'json');
  await commands['branchstate.createSnapshot'](project);
  assert.equal((await provider.getChildren(project)).find(e => e.label === 'Snapshots').description, '1');
  confirmation = true;
  await commands['branchstate.createSnapshot'](project);
  assert.equal((await provider.getChildren(project)).find(e => e.label === 'Snapshots').description, '2');
  mock.workspace.isTrusted = false;
  await commands['branchstate.status'](project);
  assert.match(errors.pop(), /trusted workspace/);
  assert.match((await provider.getChildren())[0].label, /Trust this workspace/);
  assert.deepEqual(errors, []);
});
