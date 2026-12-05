# /boot/po/po.scr: pick the slot (host override, else /boot/po/slot), verify its FIT parts and
# boot them with /boot/po/secrets.cpio appended to the initrd (ADR 0008, 0009).
# Env changes stay in RAM (no saveenv). 0x2c200000: not ${scriptaddr}, where this script runs.
if test -z "${slot}"; then load mmc 0:1 0x2c200000 /boot/po/slot && env import -t 0x2c200000 ${filesize}; fi
echo "PO slot=${slot}"
setenv ok 0
# imxtract checks each part's sha256 (verify defaults to on) and sets filesize
if load mmc 0:1 0x40000000 /boot/po/${slot}.itb && imxtract 0x40000000 kernel ${kernel_addr_r} && imxtract 0x40000000 fdt ${fdt_addr_r} && imxtract 0x40000000 ramdisk ${ramdisk_addr_r}; then setenv ok 1; fi
if test "${ok}" = 1; then
	setexpr rd_end ${ramdisk_addr_r} + ${filesize}
	# the kernel unpacks concatenated cpio archives; gen_init_cpio pads each to 512 bytes
	if load mmc 0:1 ${rd_end} /boot/po/secrets.cpio; then setexpr rd_end ${rd_end} + ${filesize}; else echo "PO: no secrets.cpio"; fi
	setexpr rd_size ${rd_end} - ${ramdisk_addr_r}
	booti ${kernel_addr_r} ${ramdisk_addr_r}:${rd_size} ${fdt_addr_r}
fi
# Only reached if load, verification or booti failed. U-Boot keeps feeding its watchdogs at
# the prompt, so never stop here: reset into the stock boot.
echo "PO: slot ${slot} failed to boot, resetting"
reset
