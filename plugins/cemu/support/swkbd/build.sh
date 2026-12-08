#!/usr/bin/env bash
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
build="$here/build"
mkdir -p "$build"
export PATH="$DEVKITPPC/bin:$DEVKITPRO/tools/bin:$PATH"
flags="-O2 -Wall -mcpu=750 -meabi -mhard-float -DESPRESSO -D__WIIU__ -D__WUT__ -isystem $DEVKITPRO/wut/include"
rplexportgen "$here/exports.def" "$build/exports.S"
powerpc-eabi-gcc $flags -c "$here/swkbd.c" -o "$build/swkbd.o"
powerpc-eabi-gcc $flags -x assembler-with-cpp -c "$build/exports.S" -o "$build/exports.o"
powerpc-eabi-gcc -specs="$DEVKITPRO/wut/share/wut.specs" -specs="$DEVKITPRO/wut/share/rpl.specs" \
  "$build/swkbd.o" "$build/exports.o" -L"$DEVKITPRO/wut/lib" -lwut -o "$build/swkbd.elf"
elf2rpl --rpl "$build/swkbd.elf" "$here/swkbd.rpl"
{
  echo "export const SWKBD_RPL = new Uint8Array(["
  od -An -v -tu1 -w64 "$here/swkbd.rpl" | sed -E 's/^ +//; s/ +/,/g; s/$/,/'
  echo "]);"
} > "$here/../../swkbd.ts"
