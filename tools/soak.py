#!/usr/bin/env python3
"""N consecutive PureOrange boots: PO -> reboot -f -> U-Boot -> PO, never through stock
(its warm reboots hang ~1 in 4). Pass per boot: PO-READY and PO-NET, not a watchdog reset.
The last cycle lets autoboot run into stock. usage: tools/po soak [N=100]
"""
import gzip, json, os, shutil, subprocess, sys, time
sys.path.insert(0, os.path.dirname(__file__))
from uart import Uart, STOP

n = int(sys.argv[1]) if len(sys.argv) > 1 else 100
cmds = [l.strip() for l in open("board/boot.cmd") if l.strip() and not l.startswith("#")]
log = f"results/uart/{time.strftime('%Y%m%d-%H%M%S')}-soak{n}.log"
u = Uart(os.environ["PO_UART"], log)
subprocess.Popen(["ssh", os.environ["PO_SSH"], "sudo -n systemctl reboot"],
                 stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
runs, t_end = [], None
for i in range(n + 1):
    r = {"i": i, "spl": u.wait(b"U-Boot SPL", 360 if i == 0 else 150)}
    if not r["spl"]:
        r["fail"] = "no SPL"; runs.append(r); break
    if i == n:                                     # done: let autoboot go to stock
        break
    if not u.wait(b"Autoboot in", 30) or not u.wait(b"=> ", 10, poke=STOP):
        r["fail"] = "no prompt"; runs.append(r); continue
    time.sleep(0.3)
    for j, line in enumerate(cmds):
        u.send(line)
        if j < len(cmds) - 1:
            u.wait(b"=> ", 30)
    k = u.wait(b"Starting kernel", 30)
    m = u.mark
    rdy = u.wait(b"PO-READY uptime=", 60)
    r["ready_s"] = float(u.buf[u.mark:u.buf.find(b"s", u.mark)]) if rdy else None
    net = u.wait(b"PO-NET ip=", 30) and u.wait(b"uptime=", 2)
    r["net_s"] = float(u.buf[u.mark:u.buf.find(b"s", u.mark)]) if net else None
    r["wdt"] = b"because of SoC watchdog reset" in u.buf[m:u.mark] and b"not because" not in u.buf[m:u.mark]
    if not (k and rdy and net) or r["wdt"]:
        r["fail"] = "kernel" if not k else "ready" if not rdy else "net" if not net else "wdt"
    else:
        u.send("reboot -f")
    runs.append(r)
    print(i, r, flush=True)

ok = [r for r in runs if "fail" not in r]
ready = sorted(r["ready_s"] for r in ok); net = sorted(r["net_s"] for r in ok)
summary = {"date": time.strftime("%Y-%m-%d"), "label": f"soak{n}", "boots": n, "pass": len(ok),
           "fail": [r for r in runs if "fail" in r],
           "ready_s_median": ready[len(ready) // 2] if ready else None, "ready_s_max": max(ready, default=None),
           "net_s_median": net[len(net) // 2] if net else None, "net_s_max": max(net, default=None)}
print(json.dumps(summary))
with open("results/measurements.jsonl", "a") as f:
    f.write(json.dumps(summary) + "\n")
u.log.close()
with open(log, "rb") as a, gzip.open(log + ".gz", "wb") as b:   # ~30 KB per boot
    shutil.copyfileobj(a, b)
os.remove(log)
