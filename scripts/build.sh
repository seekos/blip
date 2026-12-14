#!/usr/bin/env bash
#
# macOS / Linux / Windows 一键构建，产物汇总到 dist/。
#
# 产物：
#   macOS: dist/Blip.app + dist/Blip-<version>-macos-<arch>.dmg
#   Linux: dist/blip + dist/install.sh + 桌面入口与图标，构建 x64 发布包时额外生成 .tar.gz
#   Windows: dist/Blip-<version>-windows-<arch>.exe
#   Mobile: dist/Blip-<version>-ios-*.ipa + dist/Blip-<version>-android-*.apk
#
# 用法：
#   scripts/build.sh                # macOS 上构建三个桌面平台及 iOS、Android
#   scripts/build.sh -v 0.2.0       # 指定版本号
#   scripts/build.sh debug          # debug 构建
#   scripts/build.sh --no-mobile    # 仅构建桌面端
#   scripts/build.sh --no-cross     # 仅构建当前平台的桌面端及所选移动端
#   scripts/build.sh --mobile ios   # 仅额外打包指定移动端
#   scripts/build.sh -t windows-x64 # 构建 Windows x64
#   scripts/build.sh -t linux-x64   # 构建 Linux x64
#   scripts/build.sh --no-clean     # 增量构建，不清空 dist/
#   scripts/build.sh --no-icon      # macOS 跳过图标检查
#
set -euo pipefail

cd "$(dirname "$0")/.."
ROOT=$(pwd)

PROFILE="release"
CLEAN=""
WITH_ICON=1
VERSION=""
MOBILE_TARGET="auto"
DESKTOP_TARGET=""
WITH_CROSS=1
VERSION_FILE="${ROOT}/.blip-build-version"
LEGACY_VERSION_FILE="${ROOT}/.macscp-build-version"

usage() {
  echo "用法：scripts/build.sh [debug|release] [-v VERSION] [-t TARGET] [--mobile TARGET|--no-mobile] [--no-cross] [--clean|--no-clean] [--no-icon]"
  echo "  macOS 默认构建 macOS、Windows x64 和 Linux x64 桌面端"
  echo "  -t, --target     构建 windows-x64 或 linux-x64，默认保留 dist/ 并跳过移动端"
  echo "  --mobile TARGET  打包 ios、android 或 all（默认按主机选择）"
  echo "  --no-mobile      仅构建桌面端"
  echo "  --no-cross       仅构建当前平台的桌面端及所选移动端"
}

while [ $# -gt 0 ]; do
  case "$1" in
    debug|release) PROFILE="$1" ;;
    -v|--version)
      [ $# -ge 2 ] && [ -n "$2" ] \
        || { echo "$1 后缺少版本号" >&2; exit 1; }
      VERSION="$2"
      shift
      ;;
    -t|--target)
      [ $# -ge 2 ] && [ -n "$2" ] \
        || { echo "$1 后缺少目标（windows-x64 或 linux-x64）" >&2; exit 1; }
      DESKTOP_TARGET="$2"
      shift
      ;;
    --clean)       CLEAN=1 ;;
    --no-clean)    CLEAN=0 ;;
    --no-icon)     WITH_ICON=0 ;;
    --no-mobile)   MOBILE_TARGET="" ;;
    --no-cross)    WITH_CROSS=0 ;;
    --mobile)
      [ $# -ge 2 ] && [ -n "$2" ] \
        || { echo "$1 后缺少目标（ios、android 或 all）" >&2; exit 1; }
      MOBILE_TARGET="$2"
      shift
      ;;
    -h|--help)
      usage
      exit 0
      ;;
    *)
      echo "未知参数：$1" >&2
      usage >&2
      exit 1
      ;;
  esac
  shift
done

if [ -z "${VERSION}" ] && [ -s "${VERSION_FILE}" ]; then
  VERSION=$(<"${VERSION_FILE}")
fi
if [ -z "${VERSION}" ] && [ -s "${LEGACY_VERSION_FILE}" ]; then
  VERSION=$(<"${LEGACY_VERSION_FILE}")
fi
if [ -z "${VERSION}" ]; then
  VERSION=$(sed -n 's/^version *= *"\(.*\)"/\1/p' "${ROOT}/Cargo.toml" | head -1)
fi
VERSION=${VERSION#v}
[[ "${VERSION}" =~ ^[0-9]+\.[0-9]+\.[0-9]+([.-][0-9A-Za-z][0-9A-Za-z.-]*)?$ ]] \
  || { echo "版本号无效：${VERSION}（应类似 0.2.0）" >&2; exit 1; }
case "${MOBILE_TARGET}" in
  ""|auto|ios|android|all) ;;
  *) echo "移动端目标无效：${MOBILE_TARGET}（应为 ios、android 或 all）" >&2; exit 1 ;;
esac
case "${DESKTOP_TARGET}" in
  "") CLEAN=${CLEAN:-1} ;;
  windows-x64|linux-x64)
    case "${MOBILE_TARGET}" in
      ""|auto) MOBILE_TARGET="" ;;
      *) echo "指定桌面目标时不能同时使用 --mobile" >&2; exit 1 ;;
    esac
    CLEAN=${CLEAN:-0}
    ;;
  *) echo "桌面目标无效：${DESKTOP_TARGET}（应为 windows-x64 或 linux-x64）" >&2; exit 1 ;;
esac

CARGO_FLAGS=(--locked)
[ "${PROFILE}" = "release" ] && CARGO_FLAGS+=(--release)

DIST="${ROOT}/dist"
WINDOWS_OUTPUT="${DIST}/Blip-${VERSION}-windows-x86_64.exe"
LINUX_X64_OUTPUT="${DIST}/Blip-${VERSION}-linux-x86_64.tar.gz"
SVG="${ROOT}/assets/icon/blip-icon.svg"
ICNS="${ROOT}/assets/icon/AppIcon.icns"
START=$(date +%s)
PLATFORM=$(uname -s)
ARCH=$(uname -m)
WINDOWS_TARGET="x86_64-pc-windows-msvc"
LINUX_X64_TARGET="x86_64-unknown-linux-gnu"

if [ "${PLATFORM}" != "Darwin" ] || [ -n "${DESKTOP_TARGET}" ]; then
  WITH_CROSS=0
fi

WINDOWS_CARGO=(cargo build)
if [ "${WITH_CROSS}" = "1" ] || [ "${DESKTOP_TARGET}" = "windows-x64" ]; then
  case "${PLATFORM}" in
    MINGW*|MSYS*|CYGWIN*) ;;
    Darwin|Linux)
      command -v cargo-xwin >/dev/null \
        || { echo "交叉编译 Windows x64 需要 cargo-xwin（cargo install cargo-xwin --locked）" >&2; exit 1; }
      if [ "${PLATFORM}" = "Darwin" ] && command -v brew >/dev/null && brew_prefix=$(brew --prefix 2>/dev/null); then
        for toolkit in "${brew_prefix}/opt"/{llvm,lld,llvm@*,lld@*}; do
          [ ! -d "${toolkit}/bin" ] || PATH="${PATH}:${toolkit}/bin"
        done
      fi
      for tool in clang-cl lld-link llvm-rc; do
        command -v "${tool}" >/dev/null \
          || { echo "交叉编译 Windows x64 需要 PATH 中的 ${tool}" >&2; exit 1; }
      done
      WINDOWS_CARGO=(cargo xwin build)
      ;;
    *) echo "不支持的 Windows x64 构建主机：${PLATFORM}" >&2; exit 1 ;;
  esac
fi

DOCKER_CMD=(docker)
prepare_linux_docker() {
  command -v docker >/dev/null \
    || { echo "从其他平台构建 Linux x64 需要 Docker CLI" >&2; return 1; }

  if "${DOCKER_CMD[@]}" info >/dev/null 2>&1; then
    return
  fi

  if [ "${PLATFORM}" = "Darwin" ] && [ -z "${DOCKER_HOST:-}${DOCKER_CONTEXT:-}" ] && command -v colima >/dev/null; then
    local colima_profile="blip-build"
    DOCKER_CMD=(docker --context "colima-${colima_profile}")
    if ! "${DOCKER_CMD[@]}" info >/dev/null 2>&1; then
      local start_args=(start "${colima_profile}" --activate=false --ssh-config=false)
      if [ "${ARCH}" = "arm64" ] && ! colima list --json | grep -E '"name"[[:space:]]*:[[:space:]]*"blip-build"' >/dev/null; then
        start_args+=(--vm-type vz --vz-rosetta)
      fi
      echo "→ 启动 Colima 构建实例（${colima_profile}）"
      colima "${start_args[@]}" || return 1
    fi
    if "${DOCKER_CMD[@]}" info >/dev/null 2>&1; then
      return
    fi
  fi

  echo "无法连接 Docker。请启动 Docker，或清除失效的 DOCKER_HOST / DOCKER_CONTEXT 设置。" >&2
  return 1
}

if [ "${WITH_CROSS}" = "1" ] || [ "${DESKTOP_TARGET}" = "linux-x64" ]; then
  if [ "${PLATFORM}" != "Linux" ] || [ "${ARCH}" != "x86_64" ]; then
    prepare_linux_docker
  fi
fi

# 三个平台共用清理与版本逻辑，以下只处理编译产物格式差异。
if [ "${CLEAN}" = "1" ]; then
  case "${DIST}" in
    */dist) ;;
    *) echo "拒绝清空：${DIST} 不像构建产物目录" >&2; exit 1 ;;
  esac
  if [ -d "${DIST}" ]; then
    echo "→ 清空 dist/"
    rm -rf "${DIST}"
  fi
fi
mkdir -p "${DIST}"

build_windows() {
  echo "→ 构建 Windows x64（${PROFILE}）"
  "${WINDOWS_CARGO[@]}" "${CARGO_FLAGS[@]}" --target "${WINDOWS_TARGET}" --target-dir "${ROOT}/target" \
    --config 'target.x86_64-pc-windows-msvc.rustflags=["-C","target-feature=+crt-static"]'
  cp "${ROOT}/target/${WINDOWS_TARGET}/${PROFILE}/blip.exe" "${WINDOWS_OUTPUT}"
  printf '%s\n' "${VERSION}" > "${VERSION_FILE}"
  du -sh "${WINDOWS_OUTPUT}"
}

build_linux() {
  local binary="${ROOT}/target/${PROFILE}/blip"
  local target="${1:-}"
  echo "→ 构建 Linux（${PROFILE}）"
  if [ -z "${target}" ]; then
    cargo build "${CARGO_FLAGS[@]}" --target-dir "${ROOT}/target"
  elif [ "${PLATFORM}" = "Linux" ] && [ "${ARCH}" = "x86_64" ]; then
    cargo build "${CARGO_FLAGS[@]}" --target "${target}" --target-dir "${ROOT}/target"
    binary="${ROOT}/target/${target}/${PROFILE}/blip"
  else
    local image="blip-build-linux-x64:local"
    local cache="${ROOT}/target/docker-linux-x64"
    mkdir -p "${cache}"
    "${DOCKER_CMD[@]}" build --platform linux/amd64 -t "${image}" \
      -f "${ROOT}/scripts/linux-x64.Dockerfile" "${ROOT}/scripts"
    "${DOCKER_CMD[@]}" run --rm --platform linux/amd64 \
      --user "$(id -u):$(id -g)" -e HOME=/build -e CARGO_HOME=/build/cargo \
      --mount "type=bind,source=${ROOT},target=/src,readonly" \
      --mount "type=bind,source=${cache},target=/build" \
      -w /src "${image}" cargo build "${CARGO_FLAGS[@]}" --target "${target}" --target-dir /build
    binary="${cache}/${target}/${PROFILE}/blip"
  fi

  cp "${binary}" "${DIST}/blip"
  cp "${ROOT}/assets/linux/cc.rbo.blip.desktop" "${DIST}/cc.rbo.blip.desktop"
  cp "${ROOT}/docs/app-icon.png" "${DIST}/blip-app.png"
  cp "${ROOT}/scripts/install-linux.sh" "${DIST}/install.sh"
  chmod 644 "${DIST}/cc.rbo.blip.desktop" "${DIST}/blip-app.png"
  chmod +x "${DIST}/blip" "${DIST}/install.sh"
  if [ -n "${target}" ]; then
    COPYFILE_DISABLE=1 tar --format ustar -C "${DIST}" -czf "${LINUX_X64_OUTPUT}" \
      blip install.sh cc.rbo.blip.desktop blip-app.png
    du -sh "${LINUX_X64_OUTPUT}"
  fi
  printf '%s\n' "${VERSION}" > "${VERSION_FILE}"
  du -sh "${DIST}/blip"
  echo "  安装：cd \"${DIST}\" && sudo ./install.sh"
}

case "${DESKTOP_TARGET}" in
  windows-x64) build_windows; exit 0 ;;
  linux-x64) build_linux "${LINUX_X64_TARGET}"; exit 0 ;;
esac
if [ "${WITH_CROSS}" = "1" ]; then
  build_windows
  build_linux "${LINUX_X64_TARGET}"
fi

build_mobile() {
  local target="$1"
  local args=("${target}" --no-run --out "${DIST}" --version "${VERSION}")
  [ "${PROFILE}" = "release" ] && args+=(--release)
  "${ROOT}/mobile/build.sh" "${args[@]}"
}

case "${MOBILE_TARGET}" in
  auto)
    case "${PLATFORM}" in
      Darwin) build_mobile ios; build_mobile android ;;
      Linux) build_mobile android ;;
      *) echo "当前构建主机不支持移动端打包，仅构建桌面端：${PLATFORM}" ;;
    esac
    ;;
  ios)
    [ "${PLATFORM}" = "Darwin" ] \
      || { echo "iOS 只能在 macOS 上打包" >&2; exit 1; }
    build_mobile ios
    ;;
  android)
    case "${PLATFORM}" in
      Darwin|Linux) build_mobile android ;;
      *) echo "当前构建主机不支持 Android 打包：${PLATFORM}" >&2; exit 1 ;;
    esac
    ;;
  all)
    case "${PLATFORM}" in
      Darwin) build_mobile ios; build_mobile android ;;
      Linux) build_mobile android ;;
      *) echo "当前构建主机不支持移动端打包：${PLATFORM}" >&2; exit 1 ;;
    esac
    ;;
esac

if [ "${PLATFORM}" = "Linux" ]; then
  build_linux
  exit 0
fi

case "${PLATFORM}" in
  MINGW*|MSYS*|CYGWIN*)
    build_windows
    exit 0
    ;;
esac

[ "${PLATFORM}" = "Darwin" ] || {
  echo "不支持的构建主机：${PLATFORM}" >&2
  exit 1
}

# ---- 1. 图标 --------------------------------------------------------------
# 只在「没有 icns」或「svg 比 icns 新」时重生成：Chrome 渲染 + iconset
# 要 2 秒左右，每次都跑没必要，但改了 svg 忘记重跑会导致图标静默过期。
if [ "${WITH_ICON}" = "1" ]; then
  if [ ! -f "${ICNS}" ]; then
    echo "→ 图标缺失，先生成"
    "${ROOT}/scripts/make-icon.sh"
  elif [ "${SVG}" -nt "${ICNS}" ]; then
    echo "→ ${SVG##*/} 比 icns 新，重新生成图标"
    "${ROOT}/scripts/make-icon.sh"
  fi
fi

# ---- 2. 编译 + 打包 -------------------------------------------------------
# 编译交给 bundle.sh（它会跑 cargo build），这里不再单独 build 一次。
"${ROOT}/scripts/bundle.sh" "${PROFILE}" --out "${DIST}" --version "${VERSION}"

# ---- 3. DMG ---------------------------------------------------------------
DMG_STAGE=$(mktemp -d "${TMPDIR:-/tmp}/blip-dmg.XXXXXX")
trap 'rm -rf "${DMG_STAGE}"' EXIT
cp -R "${DIST}/Blip.app" "${DMG_STAGE}/Blip.app"
ln -s /Applications "${DMG_STAGE}/Applications"
DMG="${DIST}/Blip-${VERSION}-macos-${ARCH}.dmg"
rm -f "${DMG}"
if /usr/sbin/diskutil image create from --help >/dev/null 2>&1; then
  /usr/sbin/diskutil image create from --format UDZO --volumeName "Blip" \
    "${DMG_STAGE}" "${DMG}" >/dev/null
else
  /usr/bin/hdiutil create -volname "Blip" -srcfolder "${DMG_STAGE}" \
    -format UDZO "${DMG}" >/dev/null
fi
rm -rf "${DMG_STAGE}"
trap - EXIT
printf '%s\n' "${VERSION}" > "${VERSION_FILE}"

# ---- 4. 汇总 --------------------------------------------------------------
ELAPSED=$(( $(date +%s) - START ))
ARTIFACTS=("${DIST}/Blip.app" "${DMG}")
[ "${WITH_CROSS}" = "1" ] && ARTIFACTS+=("${WINDOWS_OUTPUT}" "${LINUX_X64_OUTPUT}")

echo
echo "产物（${PROFILE}，${ELAPSED}s）："
du -sh "${ARTIFACTS[@]}" | awk -F '\t' '{printf "  %-6s %s\n", $1, $2}'
echo
echo "双击启动：open \"${DIST}/Blip.app\""
