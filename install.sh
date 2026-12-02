#!/usr/bin/env sh
set -eu

REPO="${VELO_REPO:-VELORAINC/Velo}"
VERSION="${VELO_VERSION:-latest}"
INSTALL_DIR="${VELO_INSTALL_DIR:-$HOME/.local/bin}"
DATA_DIR="${VELO_DATA_DIR:-$HOME/.local/share/velo}"

fail() {
    printf 'velo: %s\n' "$*" >&2
    exit 1
}

[ "$(uname -s)" = "Linux" ] || fail "Velo currently supports Linux only."
command -v curl >/dev/null 2>&1 || fail "curl is required."
command -v tar >/dev/null 2>&1 || fail "tar is required."

case "$(uname -m)" in
    x86_64|amd64) arch="x86_64" ;;
    aarch64|arm64) fail "Velo v0.1 supports Linux x86_64 only; ARM64 is planned." ;;
    *) fail "unsupported architecture: $(uname -m)" ;;
esac

tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT HUP INT TERM

if [ -n "${VELO_ARCHIVE:-}" ]; then
    archive="$VELO_ARCHIVE"
    [ -f "$archive" ] || fail "archive not found: $archive"
else
    case "$VERSION" in
        latest)
            url="https://github.com/$REPO/releases/latest/download/velo-linux-$arch.tar.gz"
            ;;
        v*)
            url="https://github.com/$REPO/releases/download/$VERSION/velo-linux-$arch.tar.gz"
            ;;
        *)
            url="https://github.com/$REPO/releases/download/v$VERSION/velo-linux-$arch.tar.gz"
            ;;
    esac

    printf 'Downloading %s\n' "$url"
    archive="$tmp/velo.tar.gz"
    curl -fL --progress-bar "$url" -o "$archive" || fail "download failed"
fi

tar -xzf "$archive" -C "$tmp" || fail "invalid Velo archive"
[ -f "$tmp/veloc" ] || fail "archive is missing the veloc compiler"
[ -f "$tmp/runtime/velo_runtime.c" ] || fail "archive is missing the Velo runtime"

mkdir -p "$INSTALL_DIR" "$DATA_DIR/runtime"
install -m 755 "$tmp/veloc" "$INSTALL_DIR/veloc"
install -m 644 "$tmp/runtime/velo_runtime.c" "$DATA_DIR/runtime/velo_runtime.c"
if [ -f "$tmp/runtime/velo_runtime.h" ]; then
    install -m 644 "$tmp/runtime/velo_runtime.h" "$DATA_DIR/runtime/velo_runtime.h"
fi

cat > "$INSTALL_DIR/run" <<EOF
#!/usr/bin/env sh
if [ -z "\${VELO_RUNTIME:-}" ]; then
    VELO_RUNTIME="$DATA_DIR/runtime/velo_runtime.c"
    export VELO_RUNTIME
fi
exec "$INSTALL_DIR/veloc" run "\$@"
EOF
chmod 755 "$INSTALL_DIR/run"

printf '\nVelo installed successfully.\n'
printf '  compiler: %s\n' "$INSTALL_DIR/veloc"
printf '  runner:   %s\n' "$INSTALL_DIR/run"
printf '  runtime:  %s\n' "$DATA_DIR/runtime/velo_runtime.c"

if ! command -v clang >/dev/null 2>&1; then
    printf '\nwarning: clang was not found. Velo uses clang to build programs.\n'
    printf 'Install it with your package manager before running Velo code.\n'
fi

case ":$PATH:" in
    *":$INSTALL_DIR:"*) ;;
    *)
        printf '\nAdd this to your shell profile:\n  export PATH="%s:$PATH"\n' "$INSTALL_DIR"
        ;;
esac
