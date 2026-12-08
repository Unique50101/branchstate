# BranchState local MCP server

Unpublished, read-only, Node.js 22+ server. It uses the local JavaScript SDK
from the same checkout and one BranchState binary. There is no listening HTTP
port and no npm runtime dependency. Start it only from a trusted client with a
specific development project and executable. All tool calls remain inside that
user-selected project; no call can pass a binary, config path, workspace,
shell command, production URL, or write flag.

Example local MCP-client configuration (adapt to your client's settings format):

```json
{
  "mcpServers": {
    "branchstate": {
      "command": "node",
      "args": [
        "/absolute/path/to/branchstate/packages/mcp-server/index.js",
        "--binary", "/absolute/path/to/branchstate-executable",
        "--project-dir", "/absolute/path/to/dev-project"
      ]
    }
  }
}
```

Available read-only operations: project status and discovery, config validation,
branch listing and inspection without absolute resource paths, snapshot
listing and checksum verification, artifact differences, dry-run three-way
comparison, local storage statistics, project integrity verification, and working-directory inventory alongside recovery journal inspection. The new checks accept no file input, do not follow working-directory links, and do not start database services, rehearse migrations, or delete any data. It does
not accept raw shell commands or mutate project state. It does not transfer
database records or file contents. Resource names and relative artifact paths
are still visible to an authorized local MCP client; do not share a workspace
containing sensitive artifacts with an untrusted client.

This implementation supports newline-delimited JSON-RPC 2.0 over stdio and
the 2025-11-25 and 2025-06-18 protocol versions. Runtime behavior follows the
[transport](https://modelcontextprotocol.io/specification/2025-11-25/basic/transports),
[lifecycle](https://modelcontextprotocol.io/specification/2025-11-25/basic/lifecycle),
and [tools](https://modelcontextprotocol.io/specification/2025-11-25/server/tools)
sections of the MCP specification. Run `npm test` here for the protocol
test; set `BRANCHSTATE_TEST_BINARY` to the absolute CLI binary path to also
test live status, inspection, verification and diff calls.

For optional interoperability testing with the official SDK, install
`@modelcontextprotocol/sdk` in a separate test project and set
`BRANCHSTATE_TEST_MCP_SDK_ROOT` to its absolute directory when running
`npm test`. The dependency is not required by the server.
