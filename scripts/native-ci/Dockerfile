# Official Debian trixie-slim, Linux AMD64 child manifest, 2026-11-23.
FROM docker.io/library/debian@sha256:ab3b3c8c5159eebfca4376430132d53c4d425f869c765ecbe47177a030da575d

COPY trixie.sources /etc/branchstate-native.sources
COPY native-packages.sha256 /etc/branchstate-native-packages.sha256

# Use the runner's public CA bundle only for TLS. APT also requires Debian's
# embedded archive signing keys and verifies package hashes from signed metadata.
# Extract the native tools without running PostgreSQL, Redis, or Valkey package
# maintainer scripts, creating system clusters, or starting services.
RUN --mount=type=secret,id=debian-ca,required=true,mode=0444 \
    set -eux; \
    native_apt() { \
      apt-get \
        -o Dir::Etc::sourcelist=/etc/branchstate-native.sources \
        -o Dir::Etc::sourceparts=- \
        -o Acquire::https::CaInfo=/run/secrets/debian-ca \
        -o Acquire::https::Timeout=25 \
        -o Acquire::Retries=2 "$@"; \
    }; \
    export DEBIAN_FRONTEND=noninteractive; \
    native_apt update; \
    native_apt install -y --no-install-recommends \
      libatomic1 libgcc-s1 libgssapi-krb5-2 libicu76 libjemalloc2 libldap2 \
      libllvm19 liblz4-1 liblzf1 libpam0g libreadline8t64 libselinux1 \
      libssl3t64 libstdc++6 libsystemd0 libuuid1 libxml2 libxslt1.1 libzstd1 \
      passwd python3 tzdata zlib1g; \
    packages="$(mktemp -d /tmp/branchstate-debs.XXXXXX)"; \
    chmod 1777 "$packages"; \
    cd "$packages"; \
    native_apt download \
      libpq5=17.12-0+deb13u1 \
      postgresql-17=17.12-0+deb13u1 \
      postgresql-client-17=17.12-0+deb13u1 \
      redis-server=5:8.0.2-3+deb13u3 \
      redis-tools=5:8.0.2-3+deb13u3 \
      valkey-server=8.1.1+dfsg1-3+deb13u3 \
      valkey-tools=8.1.1+dfsg1-3+deb13u3; \
    for deb in ./*.deb; do \
      package="$(dpkg-deb -f "$deb" Package)"; \
      case "$package" in \
        libpq5|postgresql-17|postgresql-client-17|redis-server|redis-tools|valkey-server|valkey-tools) \
          mv -- "$deb" "$package.deb" ;; \
        *) exit 1 ;; \
      esac; \
    done; \
    sha256sum --strict --check /etc/branchstate-native-packages.sha256; \
    mkdir -p /opt/branchstate-native; \
    for deb in ./*.deb; do dpkg-deb -x "$deb" /opt/branchstate-native; done; \
    cd /; \
    rm -- "$packages"/*.deb; \
    rmdir -- "$packages"; \
    rm -rf /var/lib/apt/lists/*; \
    groupadd --gid 10001 branchstate; \
    useradd --uid 10001 --gid 10001 --no-create-home --home-dir /tmp --shell /usr/sbin/nologin branchstate

ENV PATH="/opt/branchstate-native/usr/lib/postgresql/17/bin:/opt/branchstate-native/usr/bin:/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin" \
    LD_LIBRARY_PATH="/opt/branchstate-native/usr/lib/x86_64-linux-gnu" \
    LC_ALL=C \
    HOME=/tmp

# Validate the actual executable versions as well as the package metadata.
RUN set -eu; \
    for tool in postgres initdb pg_ctl pg_dump pg_restore psql; do \
      case "$("$tool" --version)" in "$tool (PostgreSQL) 17.12"|"$tool (PostgreSQL) 17.12 "*) ;; *) exit 1 ;; esac; \
    done; \
    case "$(redis-server --version)" in *' v=8.0.2 '*) ;; *) exit 1 ;; esac; \
    case "$(valkey-server --version)" in *' v=8.1.1 '*) ;; *) exit 1 ;; esac; \
    test "$(redis-cli --version)" = "redis-cli 8.0.2"; \
    test "$(valkey-cli --version)" = "valkey-cli 8.1.1"; \
    command -v redis-check-rdb >/dev/null; \
    command -v valkey-check-rdb >/dev/null

WORKDIR /work
USER 10001:10001
