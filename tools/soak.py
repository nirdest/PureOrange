#!/usr/bin/env python3
"""N consecutive PureOrange boots: PO -> reboot -f -> U-Boot -> PO, never through stock
(its warm reboots hang ~1 in 4). Pass per boot: PO-READY and PO-NET, not a watchdog reset.
The last cycle lets autoboot run into stock. usage: tools/po soak [N=100]
env: PO_SLOT, PO_ARGS, PO_REBOOT (default "reboot -f"; e.g. "killall wpasta; sleep 1; reboot -f"
leaves the access point first)
"""
import gzip, json, os, shutil, subprocess, sys, time
sys.path.insert(0, os.path.dirname(__file__))
from uart import Uart, STOP, type_boot, stock_back, e2e_start, e2e_finish, LAST_IP

n = int(sys.argv[1]) if len(sys.argv) > 1 else 100
log = f"results/uart/{time.strftime('%Y%m%d-%H%M%S')}-soak{n}.log"
u = Uart(os.environ["PO_UART"], log)
subprocess.Popen(["ssh", os.environ["PO_SSH"], "sudo -n systemctl reboot"],
                 stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
runs, t_end = [], None
for i in range(n + 1):
    r = {"i": i, "spl": u.wait(b"U-Boot SPL", 360 if i == 0 else 150)}
    if not r["spl"]:
        r["fail"] = "no SPL"; runs.append(r); break
    # reboot -f resets in ~0.3 s; a wedged one is reset by the watchdog 15 s later. WSR (the
    # driver's "because of SoC watchdog reset") read 0 after 2 of 3 forced WDT resets: time it
    prev = runs[-1] if runs else {}
    if "reboot_at" in prev and r["spl"] - prev.pop("reboot_at") > 5:
        prev["wdt"] = True; prev["fail"] = "wdt"; print(i - 1, "reboot -f needed the watchdog", flush=True)
    if i == n:                                     # done: let autoboot go to stock
        r["stock"] = stock_back(); runs.append(r)
        break
    if not u.wait(b"=> ", 30, poke=STOP):   # stop keys from SPL on: bootdelay may be 0 (ADR 0042)
        u.reset()                            # never leave U-Boot sitting at a prompt
        r["fail"] = "no prompt"; runs.append(r); continue
    if not type_boot(u, os.environ.get("PO_SLOT"), os.environ.get("PO_ARGS", "")):   # PO_SLOT: soak a trial slot
        r["fail"] = "u-boot sync"; runs.append(r); continue
    k = u.wait(b"Starting kernel", 30)
    m = u.mark
    ip = open(LAST_IP).read().strip() if k and os.path.exists(LAST_IP) else None   # see uart.e2e_start
    job = e2e_start(ip) if ip else None
    rdy = u.wait(b"PO-READY uptime=", 60, since=m)
    r["ready_s"] = float(u.buf[u.mark:u.buf.find(b"s", u.mark)]) if rdy else None
    net = u.wait(b"PO-NET ip=", 30, since=m) and u.wait(b"uptime=", 2)
    r["net_s"] = float(u.buf[u.mark:u.buf.find(b"s", u.mark)]) if net else None
    r["wdt"] = b"because of SoC watchdog reset" in u.buf[m:u.mark] and b"not because" not in u.buf[m:u.mark]
    if not (k and rdy and net) or r["wdt"]:
        r["fail"] = "kernel" if not k else "ready" if not rdy else "net" if not net else "wdt"
    else:
        if job:
            e2e_finish(job, u.t0 + k, r, 15)
        u.send(os.environ.get("PO_REBOOT", "reboot -f")); r["reboot_at"] = time.monotonic() - u.t0
    runs.append(r)
    print(i, r, flush=True)

final = runs.pop() if runs and "stock" in runs[-1] else {"stock": False}
ok = [r for r in runs if "fail" not in r]
ready = sorted(r["ready_s"] for r in ok); net = sorted(r["net_s"] for r in ok)
e2e_s = sorted(r["e2e"] for r in ok if "e2e" in r)
summary = {"date": time.strftime("%Y-%m-%d"), "label": f"soak{n}", "boots": n, "pass": len(ok),
           "fail": [r for r in runs if "fail" in r], "stock_back": final["stock"],
           "ready_s_median": ready[len(ready) // 2] if ready else None, "ready_s_max": max(ready, default=None),
           "net_s_median": net[len(net) // 2] if net else None, "net_s_max": max(net, default=None),
           "ssh_cmd_s_median": round(e2e_s[len(e2e_s) // 2], 2) if e2e_s else None,
           "ssh_cmd_s_max": round(max(e2e_s), 2) if e2e_s else None, "ssh_cmd_n": len(e2e_s)}
print(json.dumps(summary))
with open("results/measurements.jsonl", "a") as f:
    f.write(json.dumps(summary) + "\n")
u.log.close()
with open(log, "rb") as a, gzip.open(log + ".gz", "wb") as b:   # ~30 KB per boot
    shutil.copyfileobj(a, b)
os.remove(log)
# a series passes only if every boot passed and the board handed back to stock
sys.exit(0 if len(ok) == n and final["stock"] else 1)
