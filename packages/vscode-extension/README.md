# BranchState for VS Code (preview)

Inspect the current application-state context, branches, snapshots, storage and journal counts from the **BranchState** icon in the activity bar. Right-click an item to inspect, verify, switch context, or restore into a new isolated branch. Use the command palette to show status, initialize metadata, capture a snapshot or compare two snapshots. The CLI owns all state and enforces the same rules as the terminal; switching a state context does not switch Git branches.

## Local setup

1. Install a compatible BranchState CLI separately and put it on PATH, or set **BranchState: CLI Path** in your VS Code user settings to its absolute path outside any workspace you intend to open. For a source build opened in VS Code, install the binary into a separate location instead of pointing at its `target` directory.
2. Open a trusted workspace with a development `branchstate.yml` at the folder root. Run **BranchState: Initialize Project Metadata** or `branchstate init` locally if needed. The extension does not invent a project configuration.
3. Select **BranchState** in the activity bar. Refresh after running CLI operations in a terminal. For multi-root workspaces, each local root has its own branch/snapshot tree.
4. Use original local development data only as appropriate. Snapshots contain configured data. The extension does not upload it, download a CLI, or override CLI redaction and consistency rules. Multi-resource capture that requires an explicit non-atomic override must be done in the CLI after reviewing the trade-off.

Restricted Mode disables this extension. Browser-only and virtual projects are unsupported. Writes require a dialog; deletion, garbage collection and operation abort are intentionally not exposed.

## Test and package

Run `npm test` here with Node.js 20+. Set `BRANCHSTATE_TEST_CLI` to the absolute path of a built CLI to also exercise the real CLI through this extension's process adapter. To test in the actual desktop host, launch VS Code with `code --extensionDevelopmentPath=/absolute/path/to/packages/vscode-extension /path/to/test-project`. After opening its BranchState view, check status, capture two snapshots in a single-resource project, compare them, restore into a new branch and verify that Restricted Mode disables the view.

With Microsoft's `@vscode/vsce` already installed, run `npm run package:vsix`, then use **Extensions: Install from VSIX…**. This is local packaging, not a public release.

References: [VS Code tree view API](https://code.visualstudio.com/api/extension-guides/tree-view) · [Workspace Trust guide](https://code.visualstudio.com/api/extension-guides/workspace-trust)
