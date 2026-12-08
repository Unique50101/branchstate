# BranchState’s local dashboard

A read-only interface for an existing BranchState workspace. It displays the
live branch tree, archived branch metadata, snapshot timeline, operation journal and storage totals reported by
the local engine. It is not a separate hosted product. The UI never probes a
cloud service or mutates a workspace.

```sh
# From the dashboard directory, Node.js 24 or later
npm run build
npm test
```

The build has no npm dependencies. It uses Node's built-in TypeScript type
stripping, so it validates the compiled JavaScript syntax, not the TypeScript
types. The Rust binary embeds the checked-in `dist/index.html`,
`dist/style.css` and `dist/app.js`. Refresh these outputs after modifying
`src/`. Rebuild the Rust binary to embed changes.

Open the URL printed by `branchstate dashboard`. The dashboard requests
`GET /api/v1/status` from the same loopback origin, refreshes every 15 seconds
while visible, and offers a manual refresh. If the engine disconnects, the last
loaded data remains visible with a stale-data warning. No placeholders replace
missing engine data. Older engines that do not report archives are identified
in Branch Explorer rather than being presented as an empty archive. Use the CLI
for write operations, including archive and unarchive.

Optional real-browser fixture test (not an end-to-end test of the Rust engine):

```sh
npm install --no-save --package-lock=false playwright
npx playwright install chromium
npm run test:browser
```

Set `BRANCHSTATE_TEST_CHROMIUM` to a locally installed Chromium path, or
`BRANCHSTATE_TEST_PLAYWRIGHT` to an installed Playwright module path if that
module is supplied by the environment.

To verify the UI through a real BranchState engine, build the Rust binary from
the repository root and run `npm run test:engine` here. This creates a
disposable local project, snapshots a real fixture file, forks two branches,
switches context, and confirms the compiled dashboard reflects the resulting
engine state. The script cleans up its own temporary project.
Set `BRANCHSTATE_TEST_BINARY` to override the default debug executable path.
