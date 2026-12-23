#!/usr/bin/env python3
"""Measures the memory Deskweave and the programs around it use on this Mac.

    scripts/measure-memory.py "앱만 켠 상태"

Each run prints a table and appends it to memory-results.jsonl. Numbers are the physical footprint,
the same value as Activity Monitor's Memory column. Linux is supported only to test this script.
"""

import ctypes
import json
import os
import re
import subprocess
import sys
import time
from collections import defaultdict
from dataclasses import dataclass

RESULTS = "memory-results.jsonl"
SAMPLES = 5
INTERVAL_SECONDS = 2
MB = 1024 * 1024
IS_MAC = sys.platform == "darwin"

AGENTS = {"claude": "Claude Code", "codex": "Codex", "agy": "Antigravity"}


@dataclass(frozen=True)
class Process:
    pid: int
    parent: int
    command: str

    @property
    def name(self) -> str:
        return os.path.basename(self.command.split(" ")[0])


class RusageInfoV0(ctypes.Structure):
    _fields_ = [("uuid", ctypes.c_uint8 * 16)] + [
        (name, ctypes.c_uint64)
        for name in (
            "user_time", "system_time", "pkg_idle_wkups", "interrupt_wkups", "pageins",
            "wired_size", "resident_size", "phys_footprint", "start_abstime", "exit_abstime",
        )
    ]


def list_processes() -> dict[int, Process]:
    output = subprocess.run(
        ["ps", "-axww", "-o", "pid=,ppid=,command="], capture_output=True, text=True, check=True
    ).stdout
    processes = {}
    for line in output.splitlines():
        pid, parent, command = line.split(None, 2)
        processes[int(pid)] = Process(int(pid), int(parent), command)
    return processes


def footprint(pid: int) -> int | None:
    if IS_MAC:
        info = RusageInfoV0()
        failed = ctypes.CDLL(None).proc_pid_rusage(pid, 0, ctypes.byref(info))
        return None if failed else info.phys_footprint
    try:
        with open(f"/proc/{pid}/smaps_rollup") as rollup:
            return next(int(line.split()[1]) * 1024 for line in rollup if line.startswith("Pss:"))
    except (OSError, StopIteration):
        return None


def responsible_pid(process: Process) -> int:
    """macOS starts web view processes from launchd, so their parent does not lead to the app."""
    if IS_MAC:
        return ctypes.CDLL(None).responsibility_get_pid_responsible_for_pid(process.pid)
    return process.parent


def classify(process: Process, processes: dict[int, Process]) -> str | None:
    if process.name.startswith("qemu-system") or process.name in ("emulator", "netsimd"):
        return "Android VM"
    app_pids = {p.pid for p in processes.values() if p.name.lower() == "deskweave"}
    if process.pid in app_pids:
        return "앱"
    if "webkit" in process.command.lower() and ancestor_in(process, processes, app_pids):
        return "앱 화면(WebKit)"
    is_herdr = process.name == "herdr"
    if is_herdr and "--session deskweave-" in process.command:
        return "Herdr"
    servers = {
        p.pid for p in processes.values() if p.name == "herdr" and "--session deskweave-" in p.command
    }
    if not ancestor_in(process, processes, servers, use_responsible=False):
        return None
    for name, label in AGENTS.items():
        if re.search(rf"(^|/){name}(\s|$|\.)", process.command):
            return label
    return "터미널 안의 기타 프로그램"


def ancestor_in(process, processes, targets, use_responsible=True) -> bool:
    if use_responsible and responsible_pid(process) in targets:
        return True
    seen = set()
    while process and process.pid not in seen:
        seen.add(process.pid)
        if process.parent in targets:
            return True
        process = processes.get(process.parent)
    return False


def snapshot() -> dict[str, int]:
    processes = list_processes()
    totals: dict[str, int] = defaultdict(int)
    for process in processes.values():
        group = classify(process, processes)
        if group and (size := footprint(process.pid)):
            totals[group] += size
    return dict(totals)


def system_state() -> dict[str, str | int]:
    if not IS_MAC:
        return {"memory_bytes": os.sysconf("SC_PAGE_SIZE") * os.sysconf("SC_PHYS_PAGES")}

    def output(*command: str) -> str:
        return subprocess.run(command, capture_output=True, text=True).stdout.strip()

    free = re.search(r"free percentage: (\d+)%", output("memory_pressure", "-Q"))
    return {
        "memory_bytes": int(output("sysctl", "-n", "hw.memsize")),
        "chip": output("sysctl", "-n", "machdep.cpu.brand_string"),
        "macos": output("sw_vers", "-productVersion"),
        "swap": output("sysctl", "-n", "vm.swapusage"),
        "free_percent": int(free.group(1)) if free else -1,
    }


def main() -> None:
    if len(sys.argv) != 2:
        sys.exit(__doc__)
    label = sys.argv[1]
    samples = []
    for index in range(SAMPLES):
        if index:
            time.sleep(INTERVAL_SECONDS)
        samples.append(snapshot())
    groups = sorted({group for sample in samples for group in sample})
    if not groups:
        sys.exit("Deskweave가 실행 중이 아닙니다.")
    medians = {g: sorted(s.get(g, 0) for s in samples)[SAMPLES // 2] for g in groups}
    system = system_state()

    print(f"\n{label}")
    for group, size in sorted(medians.items(), key=lambda item: -item[1]):
        print(f"  {size / MB:8.0f} MB  {group}")
    print(f"  {sum(medians.values()) / MB:8.0f} MB  합계")
    if "Android VM" in medians:
        # Seen on an M1 Pro: 5.1 to 5.7 GB here, while stopping the emulator freed about 3.2 GB.
        print("  Android VM은 실제보다 크게 나옵니다. 끄기 전후의 Mac 전체 사용량 차이로 확인하세요.")
    print(f"  Mac: {json.dumps(system, ensure_ascii=False)}")
    with open(RESULTS, "a") as results:
        row = {"label": label, "time": int(time.time()), "bytes": medians, "system": system}
        results.write(json.dumps(row, ensure_ascii=False) + "\n")


if __name__ == "__main__":
    main()
