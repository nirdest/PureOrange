#!/usr/bin/env python3
"""One-shot boot of out/ via the UART bridge, with a timestamped log.

Flow: reboot stock OS over ssh -> spam the U-Boot stop string -> type
board/boot.cmd -> wait for PO-READY -> run probes -> `reboot -f` back to stock
(if that fails, the SoC watchdog resets the board, ADR 0013) -> wait for
stock ssh. Nothing is written to SPI-NOR, U-Boot env or /boot/boot.scr.

usage: tools/po boot [label] [settle_s measure_s]
env: PO_SSH, PO_UART (local.env), PO_FINAL, PO_ARGS (appended to bootargs), PO_SLOT, PO_WAIT, PO_IPFILE
With settle/measure: boot with a longer po.reboot, wait settle_s, run rootfs/measure for measure_s.
"""
import select, os, re, socket, subprocess, sys, time

PROBES = ["uname -a", "grep -E '^(MemTotal|MemAvail|MemFree|Cached|Shmem|Slab|SUnrec|KernelStack|PageTables|AnonPages|Unevict|Percpu|Cma|Mlocked|Buffers)' /proc/meminfo; free", "cat /proc/uptime",
          "cat /sys/class/thermal/thermal_zone*/temp", "dmesg | tail -3", "ls /sys/class/net",
          "dmesg | grep -iE 'usb|mt7601|firmware|cfg80211|ehci' | tail -15"]
STOP = b"s"                                   # CONFIG_AUTOBOOT_STOP_STR on the vendor U-Boot


class Uart:
    def __init__(self, addr, log):
        host, port = addr.rsplit(":", 1)
        self.s = socket.create_connection((host, int(port)), timeout=5)
        self.s.settimeout(0.05)
        self.t0, self.buf, self.log = time.monotonic(), b"", open(log, "w")

    def pump(self):
        try:
            d = self.s.recv(4096)
        except socket.timeout:
            return
        if d:
            self.buf += d
            txt = d.decode(errors="replace")                 # logs are public: mask LAN/MACs
            txt = re.sub(r"192\.168\.\d+\.", "<lan>.", txt)
            txt = re.sub(r"(?<![\d.])100\.(6[4-9]|[7-9]\d|1[01]\d|12[0-7])\.\d+\.\d+", "<cgnat>", txt)   # Tailscale
            txt = re.sub(r"\b([0-9a-fA-F]{2}:){5}[0-9a-fA-F]{2}\b", "xx:xx:xx:xx:xx:xx", txt)
            txt = re.sub(r"\bwlx[0-9a-fA-F]{12}\b", "wlx<mac>", txt)
            txt = re.sub(r"(login\.tailscale\.com/a/)\w+", r"\1<redacted>", txt)   # one-time login URL
            self.log.write(f"[{time.monotonic() - self.t0:8.3f}] {txt!r}\n")
            self.log.flush()

    def wait(self, pat, timeout, poke=None, since=None):
        """Read until pat appears after the mark (or after `since`, for console messages that
        may arrive while we wait for something else); return elapsed host time or None."""
        end = time.monotonic() + timeout
        while time.monotonic() < end:
            if poke:
                self.s.sendall(poke)
            self.pump()
            i = self.buf.find(pat, self.mark if since is None else since)
            if i >= 0:
                self.mark = i + len(pat)
                return time.monotonic() - self.t0
        return None

    def reset(self):
        """Ctrl-C first: at a continuation prompt ("> ", an unclosed quote) a bare reset is
        only more text, and U-Boot stays at the prompt (po-once test, 2026-12-10)"""
        self.s.sendall(b"\x03")
        time.sleep(0.2)
        self.send("reset")

    def send(self, line):
        # paced: a long line sent in one burst lost its middle (UART RX overrun, tr-download)
        b = line.encode() + b"\r"
        for i in range(0, len(b), 32):
            self.s.sendall(b[i:i + 32])
            time.sleep(0.01)

    mark = 0


def stock_back(tries=31):
    """True once stock Ubuntu answers ssh (it needs ~60 s after the kernel starts)."""
    for i in range(tries):
        if subprocess.call(["ssh", "-o", "ConnectTimeout=5", os.environ["PO_SSH"], "true"],
                           stderr=subprocess.DEVNULL) == 0:
            return True
        if i < tries - 1:
            time.sleep(5)
    return False


def type_boot(u, slot=None, args=""):
    """At the U-Boot prompt: clear stray stop keys, then type board/boot.cmd (ADR 0012).
    Kernel bootargs live in the slot's script; args only append (po_args)."""
    time.sleep(0.3)
    u.s.sendall(b"\x03")              # a STOP key still in flight lands in the line ("ssetenv")
    u.wait(b"=> ", 5)
    cmds = [l.strip() for l in open("board/boot.cmd")]
    cmds = ([f"setenv po_args {args}".rstrip()] + ([f"setenv slot {slot}"] if slot else [])
            + [l for l in cmds if l and not l.startswith("#")])
    for i, line in enumerate(cmds):
        u.send(line)
        if i < len(cmds) - 1 and not u.wait(b"=> ", 30):   # the last one boots
            u.reset()                            # lost sync: back to stock, never a prompt
            return False
    return True


LAST_IP = os.path.expanduser("~/.cache/pureorange/ip")   # the board's Wi-Fi address, set by hand (not in git)
FLAG = "dd of=/dev/mmcblk0 bs=512 seek=32768 count=1 2>/dev/null; sync"   # the try-once sector (ADR 0042)
PO_SSH_OPTS = ["-o", "UserKnownHostsFile=board/known_hosts", "-o", "BatchMode=yes", "-o", "ConnectTimeout=5"]


def reboot_any(arm=False):
    """Reboot the board from whichever OS runs. The try-once flag is cleared (or, with arm, set)
    first: a bench boot stops at U-Boot anyway, and the autoboot after it must land in stock."""
    data = "printf POT1 |" if arm else "dd if=/dev/zero bs=512 count=1 2>/dev/null |"
    if subprocess.call(["ssh", "-o", "ConnectTimeout=5", os.environ["PO_SSH"], f"sudo -n sh -c '{data} {FLAG}'"],
                       stderr=subprocess.DEVNULL) == 0:
        subprocess.Popen(["ssh", os.environ["PO_SSH"], "sudo -n systemctl reboot"],
                         stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        return "stock"
    ip = open(LAST_IP).read().strip()
    if subprocess.call(["ssh", *PO_SSH_OPTS, f"root@{ip}",
                        f"{data} {FLAG}; (trap '' HUP; sleep 1; reboot -f) </dev/null >/dev/null 2>&1 &"]) == 0:
        return "pureorange"
    sys.exit("board unreachable over SSH (stock and PureOrange): check the UART")


def e2e_start(ip):
    """kernel start -> first verified SSH command (host key from board/known_hosts, key auth,
    exit 0), measured by a child process; fresh TCP attempts every 100 ms decide when to try ssh,
    so the number does not ride on SYN retransmits. Started at kernel start: the client keeps
    trying through the boot, as an impatient owner would. LAST_IP: the board's Wi-Fi address."""
    return subprocess.Popen([sys.executable, __file__, "--e2e", ip], stdout=subprocess.PIPE, text=True), time.monotonic()


def e2e_finish(job, t_kernel, out, wait=20):
    p, t_start = job
    try:
        r = p.communicate(timeout=wait)[0].split()
    except subprocess.TimeoutExpired:
        p.kill(); p.communicate(); return
    if r:
        out["e2e"] = round(float(r[0]) + (t_start - t_kernel), 3)
        out["e2e_try"] = r[1:]
    out["e2e_start"] = round(t_start - t_kernel, 2)


def e2e_child(ip):
    t0, tries = time.monotonic(), []
    socks = []   # a fresh non-blocking SYN every 100 ms, each alive 1 s: sequential 0.3 s
    while time.monotonic() < t0 + 60:   # timeouts quantised the result to ~0.3 s
        t = time.monotonic()
        k = socket.socket(); k.setblocking(False); k.connect_ex((ip, 22)); socks.append((t, k))
        for st, k in [x for x in socks if t - x[0] > 1]:
            k.close(); socks.remove((st, k))
        _, w, _ = select.select([], [k for _, k in socks], [], 0.1)
        ok = [k for k in w if k.getsockopt(socket.SOL_SOCKET, socket.SO_ERROR) == 0]
        if not ok:
            for k in w:
                socks = [x for x in socks if x[1] is not k]; k.close()
            time.sleep(max(0, 0.1 - (time.monotonic() - t)))
            continue
        for _, k in socks: k.close()
        socks = []
        r = subprocess.run(["ssh", "-o", "UserKnownHostsFile=board/known_hosts", "-o", "StrictHostKeyChecking=yes",
                            "-o", "BatchMode=yes", "-o", "ConnectTimeout=2", f"root@{ip}",
                            "cat /proc/sys/kernel/random/boot_id"], capture_output=True, stdin=subprocess.DEVNULL)
        tries.append(f"{t - t0:.2f}:{r.returncode}")
        if r.returncode == 0 and len(r.stdout.strip()) == 36:
            print(f"{time.monotonic() - t0:.3f}", *tries)
            return
        time.sleep(0.1)


def main():
    label = sys.argv[1] if len(sys.argv) > 1 else "boot"
    settle, measure = (int(sys.argv[2]), int(sys.argv[3])) if len(sys.argv) > 3 else (0, 0)
    os.makedirs("results/uart", exist_ok=True)
    log = f"results/uart/{time.strftime('%Y%m%d-%H%M%S')}-{label}.log"
    u = Uart(os.environ["PO_UART"], log)
    reboot_any()
    t = {}
    t["spl"] = u.wait(b"U-Boot SPL", 360)   # a hung stock shutdown: its WDT fires late
    # stop keys from the SPL banner on: with bootdelay=0 U-Boot checks for one only once (ADR 0042)
    t["prompt"] = u.wait(b"=> ", 30, poke=STOP)
    if not t["prompt"]:              # U-Boot may still have stopped: never leave it at a prompt
        u.reset()
        sys.exit(f"no U-Boot prompt; sent reset; see {log}")
    args = os.environ.get("PO_ARGS", "")              # e.g. po.nowdt
    if measure:
        args += f" po.reboot={settle + measure + 45}"
    if not type_boot(u, os.environ.get("PO_SLOT"), args.strip()):   # PO_SLOT: trial; slot file unchanged
        sys.exit(f"U-Boot did not answer a command; sent reset; see {log}")
    t["kernel"] = u.wait(b"Starting kernel", 30)
    job = e2e_start(open(LAST_IP).read().strip()) if t["kernel"] and os.path.exists(LAST_IP) else None
    k = u.mark                       # kmsg markers below may print during probes or measure
    t["ready"] = u.wait(b"PO-READY", 60, since=k)
    if t["ready"]:
        for p in PROBES:
            u.send(p)
            u.wait(b"# ", 5)
        if measure:
            u.send(f"sleep {settle}; measure {measure}")
            t["measure"] = u.wait(b"PO-MEASURE", settle + measure + 60)
        t["net"] = u.wait(b"PO-NET ip=", 30, since=k)
        if t["net"]:                                   # health gate: a real login from here
            ip = u.buf[u.mark:u.buf.find(b" ", u.mark)].decode()
            if os.environ.get("PO_IPFILE"):                 # host-side work during a long PO_FINAL
                open(os.environ["PO_IPFILE"], "w").write(ip)
            if job:
                e2e_finish(job, u.t0 + t["kernel"], t)
            t["ssh"] = subprocess.call(["ssh", "-o", "UserKnownHostsFile=board/known_hosts",
                                        "-o", "ConnectTimeout=5", "-o", "BatchMode=yes",
                                        "-o", "ServerAliveInterval=5", "-o", "ServerAliveCountMax=2",
                                        f"root@{ip}", "true"]) == 0
            try:                                       # M6: scrape the metrics endpoint over Wi-Fi
                import urllib.request
                m = urllib.request.urlopen(f"http://{ip}:9100/cgi-bin/metrics", timeout=5).read().decode()
                t["metrics"] = len(m.splitlines())
                u.log.write(f"[metrics]\n{m}\n")
            except OSError as e:
                t["metrics"] = f"error {e}"
        final = os.environ.get("PO_FINAL", "reboot -f")   # e.g. "killall -STOP watchdog"
        # over SSH when it works: a long line typed over UART can lose a byte and leave the shell
        # waiting for a quote (recovery-ap, 2026-12-08). Detached, output on the console log.
        if not (t.get("ssh") and subprocess.run(
                ["ssh", "-o", "UserKnownHostsFile=board/known_hosts", "-o", "BatchMode=yes",
                 "-o", "ConnectTimeout=5", "-o", "ServerAliveInterval=5", "-o", "ServerAliveCountMax=2", f"root@{ip}",
                 "cat > /tmp/final && (trap '' HUP; sh /tmp/final > /dev/console 2>&1 < /dev/null &)"],
                input=final.encode()).returncode == 0):
            u.send(final)
    t["back_spl"] = u.wait(b"U-Boot SPL", int(os.environ.get("PO_WAIT", 120)))   # PMIC reboot, else WDT; PO_WAIT: long PO_FINAL
    t["back_kernel"] = u.wait(b"Starting kernel", 60)
    ok = stock_back()
    t["stock_ssh"] = ok
    print(log)
    m = u.buf.rfind(b"PO-MEASURE secs")
    if m >= 0:
        print(u.buf[m:u.buf.find(b"\n", m)].decode(errors="replace").strip())
    print({k: (round(v, 2) if isinstance(v, float) else v) for k, v in t.items()})
    if not ok:
        print("WARNING: stock OS did not come back over ssh. If the UART is silent too, the board"
              " is hung and needs a power cycle.", file=sys.stderr)
    if os.environ.get("PO_GATE"):
        # promote only a version that booted, took a real login and handed back to stock
        sys.exit(0 if t["ready"] and t.get("ssh") and ok else 1)


if __name__ == "__main__":
    if sys.argv[1:2] == ["--e2e"]:
        e2e_child(sys.argv[2])
    elif sys.argv[1:2] == ["--stock"]:            # tools/po stock: leave PureOrange for stock
        if subprocess.call(["ssh", "-o", "ConnectTimeout=5", os.environ["PO_SSH"], "true"], stderr=subprocess.DEVNULL) != 0:
            reboot_any()
            sys.exit(0 if stock_back() else "stock did not come back")
    else:
        main()
