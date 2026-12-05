# /boot/po/po.scr (#conf: vendor U-Boot's FIT_BEST_MATCH otherwise wants a DTB description)
# pick the slot (host override, else /boot/po/slot), verify and boot its FIT.
# Env changes stay in RAM (no saveenv). 0x2c200000: not ${scriptaddr}, where this script runs.
if test -z "${slot}"; then load mmc 0:1 0x2c200000 /boot/po/slot && env import -t 0x2c200000 ${filesize}; fi
echo "PO slot=${slot}"
load mmc 0:1 0x40000000 /boot/po/${slot}.itb && bootm 0x40000000#conf
# Only reached if load or bootm failed (e.g. a FIT hash mismatch). U-Boot keeps feeding its
# watchdogs at the prompt, so never stop here: reset into the stock boot.
echo "PO: slot ${slot} failed to boot, resetting"
reset
