#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
VERSION=""
ARCH="$(dpkg --print-architecture)"
BIN_PATH="$ROOT_DIR/target/release/soulution"
OUT_DIR="$ROOT_DIR/dist"

while [[ $# -gt 0 ]]; do
  case "$1" in
    --version)
      VERSION="$2"
      shift 2
      ;;
    --arch)
      ARCH="$2"
      shift 2
      ;;
    --bin)
      BIN_PATH="$2"
      shift 2
      ;;
    --out-dir)
      OUT_DIR="$2"
      shift 2
      ;;
    *)
      echo "Unknown option: $1" >&2
      exit 1
      ;;
  esac
done

if [[ -z "$VERSION" ]]; then
  VERSION="$(awk -F'"' '/^version = /{print $2; exit}' "$ROOT_DIR/Cargo.toml")"
fi

if [[ -z "$VERSION" ]]; then
  echo "Could not determine package version" >&2
  exit 1
fi

if [[ ! -f "$BIN_PATH" ]]; then
  echo "Release binary not found at $BIN_PATH. Run 'cargo build --release' first." >&2
  exit 1
fi

WORK_DIR="$(mktemp -d)"
trap 'rm -rf "$WORK_DIR"' EXIT

PKG_ROOT="$WORK_DIR/pkg"
mkdir -p \
  "$PKG_ROOT/DEBIAN" \
  "$PKG_ROOT/usr/bin" \
  "$PKG_ROOT/usr/share/applications" \
  "$PKG_ROOT/usr/share/icons/hicolor/scalable/apps" \
  "$PKG_ROOT/usr/share/doc/soulution"

install -m 0755 "$BIN_PATH" "$PKG_ROOT/usr/bin/soulution"
if command -v strip >/dev/null 2>&1; then
  strip --strip-unneeded "$PKG_ROOT/usr/bin/soulution" || true
fi

install -m 0644 "$ROOT_DIR/packaging/linux/soulution.desktop" \
  "$PKG_ROOT/usr/share/applications/soulution.desktop"
install -m 0644 "$ROOT_DIR/assets/app-icon.svg" \
  "$PKG_ROOT/usr/share/icons/hicolor/scalable/apps/soulution.svg"
install -m 0644 "$ROOT_DIR/packaging/debian/copyright" \
  "$PKG_ROOT/usr/share/doc/soulution/copyright"
install -m 0644 "$ROOT_DIR/README.md" \
  "$PKG_ROOT/usr/share/doc/soulution/README.md"

# Detect dynamic library dependencies via dpkg-shlibdeps when available.
SHLIB_DEPS=""
if command -v dpkg-shlibdeps >/dev/null 2>&1; then
  mkdir -p "$WORK_DIR/shlib/debian"
  cat > "$WORK_DIR/shlib/debian/control" <<'EOF'
Source: soulution
Maintainer: James Angus <ejangidotcom@gmail.com>

Package: soulution
Architecture: any
EOF
  SHLIB_DEPS="$(
    cd "$WORK_DIR/shlib"
    dpkg-shlibdeps -O "$PKG_ROOT/usr/bin/soulution" 2>/dev/null \
      | sed -n 's/^shlibs:Depends=//p'
  )"
fi

# GPUI dynamically opens Vulkan, Wayland, and Fontconfig at runtime.
RUNTIME_EXTRAS="libvulkan1, libwayland-client0, libfontconfig1"
if [[ -n "$SHLIB_DEPS" ]]; then
  DEPENDS="$SHLIB_DEPS"
  for pkg in libvulkan1 libwayland-client0 libfontconfig1; do
    if ! grep -qw "$pkg" <<< "$DEPENDS"; then
      DEPENDS="$DEPENDS, $pkg"
    fi
  done
else
  DEPENDS="libc6, libfreetype6, libxcb1, libxkbcommon0, libxkbcommon-x11-0, $RUNTIME_EXTRAS"
fi

INSTALLED_SIZE="$(du -sk "$PKG_ROOT/usr" | awk '{print $1}')"

cat > "$PKG_ROOT/DEBIAN/control" <<EOF
Package: soulution
Version: ${VERSION}
Section: utils
Priority: optional
Architecture: ${ARCH}
Maintainer: James Angus <ejangidotcom@gmail.com>
Homepage: https://github.com/ejangi/soulution
Installed-Size: ${INSTALLED_SIZE}
Depends: ${DEPENDS}
Description: Offline-first structured problem solving app
 Soulution guides you through a 6-step structured problem-solving wizard
 (Define, List, Evaluate, Choose, Plan, Review) and saves each problem
 locally as a portable Markdown file with YAML frontmatter.
EOF

cat > "$PKG_ROOT/DEBIAN/postinst" <<'EOF'
#!/bin/sh
set -e
if command -v gtk-update-icon-cache >/dev/null 2>&1; then
  gtk-update-icon-cache -q -t -f /usr/share/icons/hicolor || true
fi
if command -v update-desktop-database >/dev/null 2>&1; then
  update-desktop-database -q /usr/share/applications || true
fi
EOF
chmod 0755 "$PKG_ROOT/DEBIAN/postinst"

cat > "$PKG_ROOT/DEBIAN/postrm" <<'EOF'
#!/bin/sh
set -e
if command -v gtk-update-icon-cache >/dev/null 2>&1; then
  gtk-update-icon-cache -q -t -f /usr/share/icons/hicolor || true
fi
if command -v update-desktop-database >/dev/null 2>&1; then
  update-desktop-database -q /usr/share/applications || true
fi
EOF
chmod 0755 "$PKG_ROOT/DEBIAN/postrm"

# Ensure standard Debian directory permissions (0755) regardless of host umask.
find "$PKG_ROOT" -type d -exec chmod 0755 {} +

mkdir -p "$OUT_DIR"
DEB_PATH="$OUT_DIR/soulution_${VERSION}_${ARCH}.deb"
dpkg-deb --root-owner-group --build "$PKG_ROOT" "$DEB_PATH"

echo "--- Validating $DEB_PATH ---"
dpkg-deb --info "$DEB_PATH"
echo "--- Package contents ---"
CONTENTS="$(dpkg-deb --contents "$DEB_PATH")"
printf '%s\n' "$CONTENTS"

# Verify archive integrity and required files.
dpkg-deb --fsys-tarfile "$DEB_PATH" | tar -t >/dev/null
for required in \
  "./usr/bin/soulution" \
  "./usr/share/applications/soulution.desktop" \
  "./usr/share/icons/hicolor/scalable/apps/soulution.svg" \
  "./usr/share/doc/soulution/copyright"; do
  if ! grep -Fq "$required" <<< "$CONTENTS"; then
    echo "Validation failed: missing $required in $DEB_PATH" >&2
    exit 1
  fi
done

if command -v desktop-file-validate >/dev/null 2>&1; then
  desktop-file-validate "$PKG_ROOT/usr/share/applications/soulution.desktop"
fi

if command -v lintian >/dev/null 2>&1; then
  lintian --no-tag-display-limit "$DEB_PATH" || true
fi

echo "Built and validated: $DEB_PATH"
