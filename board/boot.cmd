# Typed line by line into the U-Boot prompt by tools/po boot (ADR 0008). Never installed as
# /boot/boot.scr and never saveenv'd: the stock boot path stays untouched.
setenv bootargs earlycon=sbi console=ttyS0,115200 loglevel=7 printk.time=1 clk_ignore_unused panic=10 watchdog.open_timeout=30
load mmc 0:1 ${scriptaddr} /boot/po/po.scr
source ${scriptaddr}
