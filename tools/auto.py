#!/usr/bin/env python3
"""N unattended PureOrange boots through the SD env's try-once flag (ADR 0042): nothing is typed
at U-Boot. Each boot is armed first (stock, then PureOrange over SSH), U-Boot clears the flag and
boots the active slot; the last reboot is not armed and lands in stock. Times from the first
BootROM byte ("try sd"), the closest the bench gets to power-on. usage: tools/po auto [N=5]
"""
import json, os, statistics, subprocess, sys, time
sys.path.insert(0, os.path.dirname(__file__))
from uart import Uart, stock_back, e2e_start, e2e_finish, LAST_IP

ARM = "printf POT1 | dd of=/dev/mmcblk0 bs=512 seek=32768 2>/dev/null; sync"   # sector 16 MiB
n = int(sys.argv[1]) if len(sys.argv) > 1 else 5
log = f"results/uart/{time.strftime('%Y%m%d-%H%M%S')}-auto{n}.log"
u = Uart(os.environ["PO_UART"], log)
ip = open(LAST_IP).read().strip()
po = ["ssh", "-o", "UserKnownHostsFile=board/known_hosts", "-o", "BatchMode=yes", "-o", "ConnectTimeout=5", f"root@{ip}"]
if subprocess.call(["ssh", os.environ["PO_SSH"], f"sudo -n sh -c '{ARM}' && sudo -n systemctl reboot"]) != 0:
    sys.exit("could not arm from stock")
runs = []
for i in range(n + 1):
    r = {"i": i}
    rom = u.wait(b"try sd", 360 if i == 0 else 60)
    r["spl"] = u.wait(b"U-Boot SPL", 10)
    if i == n:
        r["stock"] = stock_back(); runs.append(r); break
    once = u.wait(b"PO once: flag cleared", 30)
    k = u.wait(b"Starting kernel", 30)
    if not (rom and once and k):
        r["fail"] = "no flag" if not once else "kernel"; runs.append(r); break
    m = u.mark
    job = e2e_start(ip)
    r["rom_kernel"] = round(k - rom, 2)
    net = u.wait(b"PO-NET ip=", 30, since=m) and u.wait(b"uptime=", 2)
    r["net_s"] = float(u.buf[u.mark:u.buf.find(b"s", u.mark)]) if net else None
    e2e_finish(job, u.t0 + k, r, 15)
    if "e2e" in r:
        r["rom_ssh"] = round(r["rom_kernel"] + r["e2e"], 2)
    arm = ARM + "; " if i < n - 1 else ""
    if subprocess.call(po + [f"{arm}(trap '' HUP; sleep 1; reboot -f) </dev/null >/dev/null 2>&1 &"]) != 0:
        u.send(f"{arm}reboot -f")               # UART fallback
    runs.append(r); print(r, flush=True)
done = [r for r in runs if "rom_ssh" in r]
s = {"date": time.strftime("%Y-%m-%d"), "label": f"auto{n}", "boots": n, "pass": len(done),
     "stock_back": runs[-1].get("stock")}
for key in ("rom_kernel", "net_s", "e2e", "rom_ssh"):
    v = [r[key] for r in done if r.get(key) is not None]
    if v:
        s[key + "_median"], s[key + "_max"] = round(statistics.median(v), 2), round(max(v), 2)
open("results/measurements.jsonl", "a").write(json.dumps(s) + "\n")
print(json.dumps(s))
