# Typed into the U-Boot prompt by tools/uart.py after "setenv po_args ..." (and "setenv slot X"
# for a trial). Never installed as /boot/boot.scr and never saveenv'd: stock stays untouched.
# Slot: host override, else /boot/po/slot. Each slot has its own script, which also carries the
# kernel bootargs, so a trial never changes how the active slot boots (ADR 0012).
# Any failure resets into stock: U-Boot feeds its watchdogs at the prompt, so never stop there.
if test -z "${slot}"; then load mmc 0:1 0x2c200000 /boot/po/slot && env import -t 0x2c200000 ${filesize}; fi
load mmc 0:1 ${scriptaddr} /boot/po/${slot}.scr && source ${scriptaddr}; reset
