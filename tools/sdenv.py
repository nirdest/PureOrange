#!/usr/bin/env python3
"""The U-Boot env that the vendor U-Boot actually loads: 16 KiB at SD byte 0x60000, one copy,
CRC32 in front (ADR 0037, 0042). Runs from the host against stock (PO_SSH, sudo).
  tools/po sd-env show      print the live env's values for the keys in board/sd-env.txt
  tools/po sd-env apply     live env + board/sd-env.txt -> SD, read back and compared
  tools/po sd-env restore   write the backup taken before the first change
Only this env region is written; never the NOR (mtd3 is not read on this board anyway).
"""
import hashlib, os, subprocess, sys, zlib

OFF, SIZE = 0x60000, 0x4000
SSH = ["ssh", os.environ["PO_SSH"]]
BACKUP = os.path.expanduser("~/.config/pureorange/bootloader-backup/sd-env-0x60000.bin")


def read():
    b = subprocess.run(SSH + [f"sudo -n dd if=/dev/mmcblk0 bs=512 skip={OFF // 512} count={SIZE // 512} iflag=direct status=none"],
                       capture_output=True, check=True).stdout
    assert len(b) == SIZE and int.from_bytes(b[:4], "little") == zlib.crc32(b[4:]), "live env: bad size or CRC"
    return b


def parse(b):
    d = {}
    for v in b[4:].split(b"\0\0")[0].split(b"\0"):
        k, _, val = v.partition(b"=")
        d[k] = val                                    # a repeated key: the last one wins, as in U-Boot
    return d


def build(d):
    data = b"\0".join(k + b"=" + v for k, v in d.items()) + b"\0\0"
    assert len(data) <= SIZE - 4, "env too large"
    data += b"\0" * (SIZE - 4 - len(data))
    return zlib.crc32(data).to_bytes(4, "little") + data


def write(b):
    h = hashlib.sha256(b).hexdigest()
    subprocess.run(SSH + [f"sudo -n dd of=/dev/mmcblk0 bs=512 seek={OFF // 512} count={SIZE // 512} conv=notrunc,fsync status=none"],
                   input=b, check=True)
    assert hashlib.sha256(read()).hexdigest() == h, "read-back differs"
    print("written, read back OK", h[:16])


ours = dict(l.encode().split(b"=", 1) for l in open("board/sd-env.txt").read().splitlines() if l and not l.startswith("#"))
cmd = sys.argv[1] if len(sys.argv) > 1 else "show"
if cmd == "show":
    d = parse(read())
    for k in ours:
        print(k.decode() + "=" + d.get(k, b"<unset>").decode())
elif cmd == "apply":
    live = read()
    if not os.path.exists(BACKUP):
        sys.exit(f"no backup at {BACKUP}: take one first")
    d = parse(live)
    d.update(ours)
    write(build(d))
elif cmd == "restore":
    write(open(BACKUP, "rb").read())
else:
    sys.exit(__doc__)
