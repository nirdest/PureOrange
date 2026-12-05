# Typed line by line into the U-Boot prompt by tools/uart.py (ADR 0008). Never installed as
# /boot/boot.scr and never saveenv'd: the stock boot path stays untouched.
# Slot: host override (PO_SLOT inserts "setenv slot X" after line 1), else /boot/po/slot.
# Each slot has its own script, so a trial never changes how the active slot boots.
# Any failure resets into stock: U-Boot feeds its watchdogs at the prompt, so never stop there.
setenv bootargs earlycon=sbi console=ttyS0,115200 loglevel=7 printk.time=1 clk_ignore_unused panic=10 watchdog.open_timeout=30
if test -z "${slot}"; then load mmc 0:1 0x2c200000 /boot/po/slot && env import -t 0x2c200000 ${filesize}; fi
load mmc 0:1 ${scriptaddr} /boot/po/${slot}.scr && source ${scriptaddr}; reset
