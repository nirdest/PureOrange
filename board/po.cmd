# /boot/po/<slot>.scr, sourced by board/boot.cmd with ${slot} set: verify the slot's FIT parts
# and boot them with /boot/po/secrets.cpio appended to the initrd (ADR 0008, 0009).
# Env changes stay in RAM (no saveenv).
# bootargs belong to the image; the safety-critical ones (clk_ignore_unused, WDT open timeout,
# panic reboot) are built into the kernel (rv2.config). ${po_args}: host experiments.
# loglevel=5: warnings and PO-* markers reach the 115200 baud console, info lines stay in dmesg;
# printing them all held kernel start -> SSH command at 3.7 s, without them 2.15 s (ADR 0036).
# driver_async_probe: Ethernet (0.27 s of PHY setup) and the SD/SDIO hosts (0.17 s) probe beside
# the other initcalls; /bin/apps and /bin/wifi wait for their devices (ADR 0038).
# po.slot: /bin/ts finds the slot's Tailscale image beside the FIT (ADR 0043)
setenv bootargs earlycon=sbi console=ttyS0,115200 loglevel=5 printk.time=1 driver_async_probe=x1_emac,sdhci-ky po.slot=${slot} ${po_args}
echo "PO slot=${slot}"
setenv ok 0
# imxtract checks each part's sha256 (verify defaults to on) and sets filesize. booti sizes
# its decompression workspace (LZ4 kernel, ADR 0040) by kernel_comp_size (vendor env: 256 MB,
# which fails): use the real size.
if load mmc 0:1 0x40000000 /boot/po/${slot}.itb && imxtract 0x40000000 kernel ${kernel_addr_r} && setenv kernel_comp_size ${filesize} && imxtract 0x40000000 fdt ${fdt_addr_r} && imxtract 0x40000000 ramdisk ${ramdisk_addr_r}; then setenv ok 1; fi
if test "${ok}" = 1; then
	setexpr rd_end ${ramdisk_addr_r} + ${filesize}
	# layers (P3): extra cpio archives after the base, each sha256-checked; a bad one is skipped
	if imxtract 0x40000000 tailscale ${rd_end}; then setexpr rd_end ${rd_end} + ${filesize}; else echo "PO: no tailscale layer"; fi
	# the kernel unpacks concatenated cpio archives; gen_init_cpio pads each to 512 bytes
	if load mmc 0:1 ${rd_end} /boot/po/secrets.cpio; then setexpr rd_end ${rd_end} + ${filesize}; else echo "PO: no secrets.cpio"; fi
	# the apps region map (ADR 0027), device-specific like the secrets; absent: no apps region
	if load mmc 0:1 ${rd_end} /boot/po/apps.cpio; then setexpr rd_end ${rd_end} + ${filesize}; fi
	setexpr rd_size ${rd_end} - ${ramdisk_addr_r}
	booti ${kernel_addr_r} ${ramdisk_addr_r}:${rd_size} ${fdt_addr_r}
fi
# Only reached if load, verification or booti failed. U-Boot keeps feeding its watchdogs at
# the prompt, so never stop here: reset into the stock boot.
echo "PO: slot ${slot} failed to boot, resetting"
reset
