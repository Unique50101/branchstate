# Native integration test image

This image is only for the BranchState Linux CLI integration job. It does not
publish anything, install database packages on the runner, or start services
during the image build.

The image uses [Debian's official Docker image](https://hub.docker.com/_/debian)
at its Linux AMD64 content digest. It downloads dependencies from the [frozen
Debian snapshot](https://snapshot.debian.org/archive/debian/20261208T000000Z/).
APT must verify that snapshot against the Debian archive keyring in the base
image. The seven exact native packages are also checked against the committed
SHA-256s. They contain PostgreSQL 17.12, Redis 8.0.2 and Valkey 8.1.1. The host
CA bundle is passed only to BuildKit as a temporary TLS trust input.

Run from the repository root on Linux AMD64 with Docker/BuildKit and Rust:

```sh
cargo build --locked --bin branchstate
DOCKER_BUILDKIT=1 docker build --pull --platform linux/amd64 \
  --secret id=debian-ca,src=/etc/ssl/certs/ca-certificates.crt \
  --tag branchstate-native-test:local scripts/native-ci
docker run --rm --init --network none --read-only --user 10001:10001 \
  --cap-drop ALL --security-opt no-new-privileges --pids-limit 128 \
  --memory 2g --cpus 2 --tmpfs /tmp:rw,nosuid,nodev,mode=1777,size=1g \
  --mount "type=bind,src=$PWD/target/debug/branchstate,dst=/work/branchstate,readonly" \
  --mount "type=bind,src=$PWD/scripts/verify-native-workflow.py,dst=/work/verify-native-workflow.py,readonly" \
  branchstate-native-test:local \
  python3 /work/verify-native-workflow.py /work/branchstate
```

Only authenticated container-loopback connections are available during the
fixture run. No database protocol or port is exposed to the host. Temp data
lives in a disposable 1 GiB tmpfs. A package change requires checking the
new package version and SHA-256 against a verified, dated Debian index and
changing both the Dockerfile assertions and the pin file.
