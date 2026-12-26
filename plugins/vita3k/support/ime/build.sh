#!/usr/bin/env bash
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
build="$here/build"
mkdir -p "$build/stubs"
export PATH="$VITASDK/bin:$PATH"
vita-libs-gen-2 -yml="$here/taihen.yml" -output="$build/stubs" -cmake=true
arm-vita-eabi-gcc -x assembler-with-cpp -DGEN_WEAK_EXPORTS=0 -c "$build/stubs/"*.S -o "$build/taihen.o"
arm-vita-eabi-gcc -O2 -Wall -Wl,-q -nostdlib "$here/ime.c" "$build/taihen.o" \
  -lSceIofilemgr_stub -lSceKernelModulemgr_stub -lSceLibKernel_stub -lSceProcessmgr_stub -lgcc -o "$build/ime.elf"
vita-elf-create -e "$here/exports.yml" "$build/ime.elf" "$build/ime.velf"
vita-make-fself -c "$build/ime.velf" "$here/ime.suprx"
{
  echo "export const IME_SUPRX = new Uint8Array(["
  od -An -v -tu1 -w64 "$here/ime.suprx" | sed -E 's/^ +//; s/ +/,/g; s/$/,/'
  echo "]);"
} > "$here/../../ime.ts"
