'use strict';

const vscode = require('vscode');
const {checkName, executable, runCli} = require('./cli');

const localFolders = () => (vscode.workspace.workspaceFolders || []).filter(folder => folder.uri.scheme === 'file');
const configPath = 'branchstate.yml';

async function cli(folder, op, ...args) {
  if (!vscode.workspace.isTrusted) throw new Error('BranchState requires a trusted workspace.');
  if (!localFolders().some(candidate => candidate.uri.toString() === folder.uri.toString())) {
    throw new Error('The project is not an open local workspace folder.');
  }
  const cliPath = vscode.workspace.getConfiguration('branchstate').inspect('cliPath');
  const binary = await executable(cliPath?.globalValue || '', localFolders().map(f => f.uri.fsPath));
  return runCli(binary, folder.uri.fsPath, op, ...args);
}

class Provider {
  changed = new vscode.EventEmitter();
  onDidChangeTreeData = this.changed.event;
  refresh() { this.changed.fire(undefined); }
  dispose() { this.changed.dispose(); }

  getTreeItem(node) {
    const item = new vscode.TreeItem(node.label, node.children || node.kind === 'project'
      ? (node.kind === 'project' ? vscode.TreeItemCollapsibleState.Expanded : vscode.TreeItemCollapsibleState.Collapsed)
      : vscode.TreeItemCollapsibleState.None);
    item.description = node.description;
    item.iconPath = new vscode.ThemeIcon(node.icon || 'info');
    item.contextValue = node.kind;
    return item;
  }

  async getChildren(node) {
    if (!vscode.workspace.isTrusted) return [{label: 'Trust this workspace to use BranchState', icon: 'shield'}];
    if (!node) return localFolders().map(folder => ({kind: 'project', label: folder.name, folder, icon: 'root-folder'}));
    if (node.kind !== 'project') return node.children || [];
    try {
      await vscode.workspace.fs.stat(vscode.Uri.joinPath(node.folder.uri, configPath));
    } catch {
      return [{label: 'No branchstate.yml at project root', icon: 'file'}];
    }
    try {
      const data = await cli(node.folder, 'status');
      const entries = [
        {label: 'Active context', description: data.active, icon: 'check'},
        {label: 'Branches', description: String(data.branches.length), icon: 'git-branch',
          children: data.branches.map(branch => ({kind: 'branch', name: branch.name, folder: node.folder,
            label: branch.name, description: branch.name === data.active ? 'active' : branch.parent ? 'from ' + branch.parent : '',
            icon: 'git-branch'}))},
        {label: 'Snapshots', description: String(data.snapshots.length), icon: 'archive',
          children: data.snapshots.map(snapshot => ({kind: 'snapshot', name: snapshot.name, folder: node.folder,
            label: snapshot.name, description: snapshot.branch + ' · ' + snapshot.consistency, icon: 'archive'}))},
        {label: 'Stored bytes', description: String(data.storage.stored_bytes), icon: 'database'},
        {label: 'Journal entries', description: String(data.operations.length), icon: 'history'}
      ];
      for (const group of entries) if (group.children && !group.children.length) group.children = [{label: 'None yet'}];
      return entries;
    } catch (error) {
      return [{label: 'Status unavailable', description: error.message, icon: 'warning'}];
    }
  }
}

async function pickFolder() {
  const folders = localFolders();
  if (folders.length === 1) return folders[0];
  return (await vscode.window.showQuickPick(folders.map(folder => ({label: folder.name, description: folder.uri.fsPath, folder})),
    {placeHolder: 'Select a BranchState workspace folder'}))?.folder;
}
async function named(prompt) {
  return vscode.window.showInputBox({prompt, validateInput(value) {
    try { checkName(value); } catch (error) { return error.message; }
  }});
}
async function confirm(message, action) {
  return await vscode.window.showWarningMessage(message, {modal: true}, action) === action;
}
async function showJSON(value) {
  const document = await vscode.workspace.openTextDocument({language: 'json', content: JSON.stringify(value, null, 2)});
  await vscode.window.showTextDocument(document, {preview: true});
}

function activate(context) {
  const provider = new Provider();
  context.subscriptions.push(provider, vscode.window.registerTreeDataProvider('branchstate.state', provider),
    vscode.workspace.onDidChangeWorkspaceFolders(() => provider.refresh()),
    vscode.workspace.onDidGrantWorkspaceTrust(() => provider.refresh()),
    vscode.workspace.onDidChangeConfiguration(e => {if (e.affectsConfiguration('branchstate.cliPath')) provider.refresh();}));
  const commands = {
    refresh: () => provider.refresh(),
    status: (_node, folder) => cli(folder, 'status').then(showJSON),
    init: async (_node, folder) => {
      if (await confirm('Initialize BranchState metadata in ' + folder.name + '? A development branchstate.yml must already exist.', 'Initialize')) {
        await cli(folder, 'init');
        provider.refresh();
      }
    },
    inspectBranch: ({name}, folder) => cli(folder, 'branchInspect', name).then(showJSON),
    inspectSnapshot: ({name}, folder) => cli(folder, 'snapshotInspect', name).then(showJSON),
    verify: ({name}, folder) => cli(folder, 'snapshotVerify', name).then(showJSON),
    createSnapshot: async (_node, folder) => {
      const name = await named('Snapshot name');
      if (name && await confirm('Capture configured data in an on-disk snapshot named ' + name + '?', 'Create Snapshot')) {
        await cli(folder, 'snapshotCreate', name);
        provider.refresh();
      }
    },
    checkout: async ({name}, folder) => {
      if (await confirm('Switch the BranchState context to ' + name + '? This does not switch your Git branch.', 'Switch Context')) {
        await cli(folder, 'checkout', name);
        provider.refresh();
      }
    },
    restore: async ({name}, folder) => {
      const branch = await named('New isolated branch name');
      if (branch && await confirm('Restore ' + name + ' into a new isolated branch named ' + branch + '?', 'Restore Into New Branch')) {
        await cli(folder, 'restore', name, branch);
        provider.refresh();
      }
    },
    diff: async (_node, folder) => {
      const {snapshots} = await cli(folder, 'status');
      if (snapshots.length < 2) return vscode.window.showInformationMessage('Create at least two snapshots to compare them.');
      const choices = snapshots.map(snapshot => ({label: snapshot.name, description: snapshot.branch}));
      const before = await vscode.window.showQuickPick(choices, {placeHolder: 'Before snapshot'});
      if (!before) return;
      const after = await vscode.window.showQuickPick(choices.filter(c => c !== before), {placeHolder: 'After snapshot'});
      if (after) await cli(folder, 'diff', before.label, after.label).then(showJSON);
    }
  };
  for (const [name, handler] of Object.entries(commands)) {
    context.subscriptions.push(vscode.commands.registerCommand('branchstate.' + name, async node => {
      try {
        if (!vscode.workspace.isTrusted) throw new Error('BranchState requires a trusted workspace.');
        if (name === 'refresh') { handler(); return; }
        if (!localFolders().length) throw new Error('Open a local workspace folder to use BranchState.');
        if (['inspectBranch','inspectSnapshot','verify','checkout','restore'].includes(name) && !node?.folder) {
          throw new Error('Select an item in the BranchState tree first.');
        }
        const folder = node?.folder || await pickFolder();
        if (folder) await handler(node, folder);
      } catch (error) { vscode.window.showErrorMessage(error.message); }
    }));
  }
}

module.exports = {activate};
