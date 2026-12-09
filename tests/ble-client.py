#!/usr/bin/env python3
"""BLE recovery client (ADR 0023), the scripted twin of the web page.
usage: ble-client.py SSID PASSPHRASE, or both on stdin (one per line; keeps them out of argv)
(recovery passphrase from ~/.config/pureorange/recovery-psk)
needs: pip install bleak cryptography"""
import asyncio, hashlib, os, sys
from bleak import BleakClient, BleakScanner
from cryptography.hazmat.primitives.ciphers.aead import AESGCM

SVC = "0a7e0001-5e1f-4b8e-9c3a-2f6d8b1e7c40"
NONCE, REQ = SVC.replace("0001", "0002", 1), SVC.replace("0001", "0003", 1)

async def main(ssid, psk, timeout=float(os.environ.get("BLE_SCAN", 180))):
    rec = open(os.path.expanduser("~/.config/pureorange/recovery-psk")).read().strip()
    key = hashlib.pbkdf2_hmac("sha256", rec.encode(), b"PureOrange BLE recovery", 600000)
    # a phone's LE connect sometimes times out (BlueZ: about every other run); scan and connect
    # again, as a person would tap again
    for attempt in range(3):
        dev = await BleakScanner.find_device_by_filter(lambda d, a: SVC in a.service_uuids, timeout=timeout)
        if not dev:
            sys.exit("FAIL: PureOrange not advertising")
        try:
            async with BleakClient(dev, timeout=20) as c:
                nonce = await c.read_gatt_char(NONCE)
                iv = os.urandom(12)
                s = ssid.encode()
                msg = iv + AESGCM(key).encrypt(iv, bytes([len(s)]) + s + psk.encode(), nonce)
                await c.write_gatt_char(REQ, msg, response=True)
            break
        except Exception as e:
            print(f"attempt {attempt + 1}: {type(e).__name__}", file=sys.stderr)
    else:
        sys.exit("FAIL: no connection")
    print("sent")

args = sys.argv[1:3] if len(sys.argv) > 2 else sys.stdin.read().split("\n")[:2]
asyncio.run(main(*args))
