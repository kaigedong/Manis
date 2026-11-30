#!/usr/bin/env bash
# Builds the Manis Android debug APK: JNI bridge, bundled Mihomo core, then Gradle.
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
export ANDROID_HOME="${ANDROID_HOME:-$HOME/Android/Sdk}"
if [[ -z "${ANDROID_NDK_HOME:-}" ]]; then
  ANDROID_NDK_HOME="$(find "$ANDROID_HOME/ndk" -mindepth 1 -maxdepth 1 -type d | sort | tail -1)"
  export ANDROID_NDK_HOME
fi

ABI="${1:-arm64-v8a}"
JNI_DIR="$ROOT/android/app/src/main/jniLibs/$ABI"
mkdir -p "$JNI_DIR"

echo "Building manis-android for $ABI" >&2
cargo ndk -t "$ABI" -o "$ROOT/android/app/src/main/jniLibs" build -p manis-android --release

if [[ "${MANIS_SKIP_CORE_BUILD:-0}" != "1" ]]; then
  "$ROOT/android/build-core.sh" "$ABI" "$JNI_DIR/libmihomo.so"
fi

cd "$ROOT/android"
gradle_args=(--no-daemon "-PmanisAbi=$ABI")
if [[ -n "${MANIS_PACKAGE_VERSION:-}" ]]; then
  gradle_args+=("-PmanisVersionName=${MANIS_PACKAGE_VERSION}-android")
fi
if [[ -n "${MANIS_ANDROID_VERSION_CODE:-}" ]]; then
  gradle_args+=("-PmanisVersionCode=${MANIS_ANDROID_VERSION_CODE}")
fi

gradle_cmd="./gradlew"
if [[ -n "${MANIS_GRADLE:-}" ]]; then
  gradle_cmd="$MANIS_GRADLE"
fi

max_attempts="${MANIS_GRADLE_RETRIES:-3}"
attempt=1
while true; do
  if "$gradle_cmd" "${gradle_args[@]}" assembleDebug; then
    break
  fi
  if (( attempt >= max_attempts )); then
    exit 1
  fi
  wait_secs=$(( attempt * 15 ))
  echo "Gradle assembleDebug failed (attempt ${attempt}/${max_attempts}); retrying in ${wait_secs}s..." >&2
  sleep "$wait_secs"
  attempt=$(( attempt + 1 ))
done
