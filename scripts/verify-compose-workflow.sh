#!/usr/bin/env bash
# Run only against a local Linux Docker daemon with the pinned synthetic fixture image.
set -euo pipefail
umask 077

cli=$(realpath -- "${1:?usage: verify-compose-workflow.sh /path/to/branchstate [--config-only]}")
mode=${2:-}
[[ -x "$cli" && ( -z "$mode" || "$mode" == --config-only ) && $# -le 2 ]]
work=$(mktemp -d)
trap 'rm -rf -- "$work"' EXIT
mkdir -p "$work/home" "$work/docker-config" "$work/project/uploads" "$work/project/unrelated"
image='docker.io/library/debian@sha256:ab3b3c8c5159eebfca4376430132d53c4d425f869c765ecbe47177a030da575d'
project=$work/project
printf 'COMPOSE_PROJECT_NAME=unrelated-fixture\n' >"$project/.env"
printf 'base\n' >"$project/uploads/message.txt"
printf 'not for the container\n' >"$project/unrelated/private.txt"
printf 'bad override: [\n' >"$project/compose.override.yml"
cat >"$project/branchstate.yml" <<'YAML'
version: 1
project:
  name: compose-example
  environment: development
resources:
  uploads:
    adapter: local-files
    path: uploads
YAML
bs() { "$cli" --json --project-dir "$project" "$@"; }
local_docker() {
  env -i HOME="$work/home" PATH="$PATH" DOCKER_CONFIG="$work/docker-config" \
    docker --host unix:///var/run/docker.sock "$@"
}
compose_config() {
  if [[ "$mode" == --config-only && -n "${BRANCHSTATE_COMPOSE_CONFIG_BIN:-}" ]]; then
    [[ "$BRANCHSTATE_COMPOSE_CONFIG_BIN" == /* && -x "$BRANCHSTATE_COMPOSE_CONFIG_BIN" ]]
    env -i HOME="$work/home" PATH="$PATH" DOCKER_CONFIG="$work/docker-config" \
      "$BRANCHSTATE_COMPOSE_CONFIG_BIN" --env-file /dev/null -f "$1" config --format json
  else
    local_docker compose --env-file /dev/null -f "$1" config --format json
  fi
}

bs init > /dev/null
bs snapshot create --name baseline >/dev/null
bs branch create first --snapshot baseline >"$work/first.inspect.json"
bs branch create second --snapshot baseline >"$work/second.inspect.json"
for branch in first second; do
  mount=$(python3 -c 'import json,sys; print(json.load(open(sys.argv[1]))["resources"]["uploads"])' "$work/$branch.inspect.json")
  printf '%s\n' "$branch" >"$mount/message.txt"
  bs compose render --branch "$branch" --image "$image" \
    --run-as "$(id -u):$(id -g)" --mount uploads >"$project/$branch.compose.json"
  compose_config "$project/$branch.compose.json" >"$work/$branch.effective.json"
done

python3 - "$work" <<'PY'
import json, sys
from pathlib import Path
working = Path(sys.argv[1])
names, sources = set(), set()
for name in ('first', 'second'):
    effective = json.loads((working / f'{name}.effective.json').read_text())
    plan = json.loads((working / 'project' / f'{name}.compose.json').read_text())
    inspect = json.loads((working / f'{name}.inspect.json').read_text())
    assert effective['name'] == plan['name'] and effective['name'].startswith('bs-')
    names.add(effective['name'])
    assert set(effective['services']) == {'app'}
    app = effective['services']['app']
    assert app['network_mode'] == 'none' and app['pull_policy'] == 'never'
    assert app['read_only'] and app['cap_drop'] == ['ALL']
    assert not app.get('ports') and not app.get('environment') and not app.get('privileged')
    assert len(app['volumes']) == 1
    bind = app['volumes'][0]
    assert bind['source'] == inspect['resources']['uploads']
    assert bind['read_only'] and not bind['bind'].get('create_host_path', False)
    assert bind['target'] == '/branchstate/uploads'
    sources.add(bind['source'])
assert len(names) == len(sources) == 2
PY

if [[ "$mode" == --config-only ]]; then
  printf 'PASS: Compose accepted two isolated documents without starting containers.\n'
  exit 0
fi

local_docker image inspect "$image" >/dev/null
probe='test "$(cat /branchstate/uploads/message.txt)" = "$1";
if touch /branchstate/uploads/should-not-exist 2>/dev/null; then exit 8; fi;
test ! -e /branchstate/unrelated && test ! -e /branchstate/uploads/private.txt;
set -- /sys/class/net/*; test "$#" -eq 1 && test "${1##*/}" = lo;
grep -Eq "^CapEff:[[:space:]]+0+$" /proc/self/status;
grep -Eq "^NoNewPrivs:[[:space:]]+1$" /proc/self/status;
touch /tmp/smoke-test'
for branch in first second; do
  timeout --signal=TERM --kill-after=10s 90s env -i HOME="$work/home" PATH="$PATH" \
    DOCKER_CONFIG="$work/docker-config" docker --host unix:///var/run/docker.sock compose \
    --env-file /dev/null -f "$project/$branch.compose.json" run --rm --no-deps --pull never -T app \
    /bin/sh -ceu "$probe" fixture "$branch"
  mount=$(python3 -c 'import json,sys; print(json.load(open(sys.argv[1]))["resources"]["uploads"])' "$work/$branch.inspect.json")
  test ! -e "$mount/should-not-exist"
done

test "$(cat "$project/uploads/message.txt")" = base
test "$(cat "$project/unrelated/private.txt")" = 'not for the container'
bs restore baseline --new-branch recovered >"$work/restored.inspect.json"
restored=$(python3 -c 'import json,sys; print(json.load(open(sys.argv[1]))["resources"]["uploads"])' "$work/restored.inspect.json")
test "$(cat "$restored/message.txt")" = base
bs project verify >/dev/null
printf 'PASS: two real Compose jobs saw only their read-only branch files, and restore preserved the baseline.\n'
