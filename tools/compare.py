#!/usr/bin/env python3
"""Sample running macOS Figma apps without reading titles, URLs or page contents."""
import argparse
import ctypes as c
import json
import statistics
import subprocess
import time

# macOS proc_info_private.h and resource.h. Refuse to guess ownership by PID order.
PROC_PIDCOALITIONINFO = 20
RUSAGE_INFO_V2 = 2
HOSTS = {"Figma.app/Contents/MacOS/Figma": "Figma",
         "figma-plus.app/Contents/MacOS/figma-plus": "figma-plus"}


class Usage(c.Structure):
    _fields_ = [("uuid", c.c_uint8 * 16)] + [
        (key, c.c_uint64) for key in
        "user system pkg interrupts pageins wired resident footprint start".split()
    ] + [("rest", c.c_uint64 * 9)]


def coalition(lib, pid):
    ids = (c.c_uint64 * 16)()
    size = lib.proc_pidinfo(pid, PROC_PIDCOALITIONINFO, c.c_uint64(0), ids, c.sizeof(ids))
    return ids[0] if size >= 8 and ids[0] else None


def snapshot(lib):
    hosts, processes = {}, []
    lines = subprocess.check_output(["ps", "-axo", "pid=,comm="], text=True, errors="replace")
    for line in lines.splitlines():
        fields = line.split(None, 1)
        if len(fields) < 2:
            continue
        number, path = fields
        host = next((name for suffix, name in HOSTS.items() if path.endswith("/" + suffix)), None)
        if not host and "/Figma.app/" not in path and "/com.apple.WebKit." not in path:
            continue
        pid = int(number)
        group = coalition(lib, pid)
        if host:
            if not group or group in hosts or host in hosts.values():
                raise SystemExit("Ambiguous app ownership. Run one instance per app.")
            hosts[group] = host
        processes.append((group, pid))
    if not hosts:
        raise SystemExit("No supported app running.")
    result = {app: {} for app in hosts.values()}
    for group, pid in processes:
        if group not in hosts:
            continue
        info = Usage()
        if lib.proc_pid_rusage(pid, RUSAGE_INFO_V2, c.byref(info)):
            raise SystemExit(f"Process {pid} unavailable. Retry with stable tabs.")
        result[hosts[group]][(pid, info.start)] = (
            info.footprint, info.user + info.system)
    return result


def summarize(frames, seconds, ns_per_tick):
    if any(frame.keys() != frames[0].keys() for frame in frames):
        raise SystemExit("App list changed during sampling. Retry.")
    result = {}
    for app in frames[0]:
        samples = [f[app] for f in frames]
        if any(s.keys() != samples[0].keys() for s in samples):
            raise SystemExit(f"{app} process list changed. Wait for loading to finish and retry.")
        totals = [sum(row[0] for row in s.values()) / 2**20 for s in samples]
        cpu = sum(row[1] - samples[0][key][1] for key, row in samples[-1].items())
        result[app] = dict(processes=len(samples[0]),
                           median_MiB=round(statistics.median(totals), 1),
                           peak_MiB=round(max(totals), 1),
                           delta_MiB=round(totals[-1] - totals[0], 1),
                           cpu_pct_one_core=round(cpu * ns_per_tick / seconds / 1e7, 2))
    return result


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--seconds", type=int, default=30)
    parser.add_argument("--interval", type=int, default=2)
    args = parser.parse_args()
    if not 1 <= args.interval <= args.seconds:
        parser.error("Expected 1 <= interval <= seconds")
    lib = c.CDLL("/usr/lib/libproc.dylib")
    scale = (c.c_uint32 * 2)()
    if c.CDLL(None).mach_timebase_info(scale) or not scale[1]:
        raise SystemExit("Cannot convert CPU ticks")
    frames = [snapshot(lib)]
    start = time.monotonic()
    for offset in range(args.interval, args.seconds + args.interval, args.interval):
        time.sleep(max(0, start + min(offset, args.seconds) - time.monotonic()))
        frames.append(snapshot(lib))
    seconds = time.monotonic() - start
    print(json.dumps(dict(seconds=round(seconds, 2), samples=len(frames),
                          apps=summarize(frames, seconds, scale[0] / scale[1])), indent=2))


if __name__ == "__main__":
    main()
