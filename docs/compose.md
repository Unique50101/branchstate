# Read-only Compose jobs

Use this to run an offline, trusted development image against a selected branch's files, for example to inspect generated assets or run a read-only check. Begin on a Linux machine with a local Docker Engine, Compose v2, and a non-root host user. Docker Desktop and rootless UID remapping are not verified. Nothing launches until you run Docker yourself.

1. Create an isolated BranchState branch. `main` and archived branches are not allowed.
2. Choose an image you trust that is already present in the **local** Docker image store. Set `IMAGE` to its fully qualified `registry.example/team/image@sha256:…` reference, with all 64 digest characters. The image must be able to run without network access, as the owner of the branch files, with a read-only root filesystem. Do not pass credentials in the image reference.
3. With `IMAGE` set, render a Compose file at a **new** path and validate the generated model. The document is JSON, accepted by Compose as a YAML subset.

```sh
set -o noclobber
branchstate compose render --branch experiment --image "$IMAGE" \
  --run-as "$(id -u):$(id -g)" --mount uploads > experiment.compose.json
docker --host unix:///var/run/docker.sock compose --env-file /dev/null \
  -f experiment.compose.json config --quiet
```

If the configuration resolves only to the reviewed generated file, run the application's default image entry point:

```sh
docker --host unix:///var/run/docker.sock compose --env-file /dev/null \
  -f experiment.compose.json run --rm --no-deps app
```

Repeat `--mount` for each configured `local-files` directory to expose at `/branchstate/<resource>`. Only explicitly chosen directories from the selected branch are included. BranchState does not read your `.env` or existing Compose files. The generated model requests no network, ports, credential forwarding, privileged mode or automatic pulls. It uses read-only mounts, disables automatic creation of missing bind paths and drops Linux capabilities. Do not merge this file with arbitrary overrides or point Docker at a remote host. A project name scopes Compose naming, but does not make containers a security boundary for untrusted code, untrusted host directories, or unreviewed images.

This is not a database or orchestration adapter. The generator does not bind SQLite databases, manage native services inside Compose, check app health, or start and stop containers. It does not prevent you from changing a host path after generation. Rerender after moving the project. If a file needs to change, edit the branch's own working copy rather than remounting its storage writable.

The [synthetic Compose acceptance test](../scripts/verify-compose-workflow.sh) checks two independent branch mounts, preservation of the source and an unrelated directory, and a verified restore. It can validate the generated documents without a daemon using `--config-only` and an absolute `BRANCHSTATE_COMPOSE_CONFIG_BIN` pointing to a trusted standalone Compose v2 executable. Without `--config-only`, it uses the local Linux Docker socket and an already available, digest-pinned Debian fixture image; it does not pull images itself.

References: [Compose container options](https://docs.docker.com/reference/compose-file/container-spec/) and [project-name precedence](https://docs.docker.com/compose/how-tos/project-name/).
