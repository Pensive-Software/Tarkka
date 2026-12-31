"""Keeps half of the processor free of T3 Code's agents, such as while the user plays a game.

On Linux, T3 Code runs its agents in one systemd slice. They get half of the cores, which nothing else
then has to share with them, and a cap at half of the time, which also holds for an agent that just
started and isn't on those cores yet. A game drops far more frames with only one of the two. It lasts
until the user turns it off or logs out.
"""

import os
import subprocess
from functools import cache
from pathlib import Path

SLICE = "app-t3code-agents.slice"
CPUS = Path("/sys/devices/system/cpu")


def systemctl(*args):
    command = ["systemctl", "--user", *args]
    return subprocess.run(command, check=True, capture_output=True, text=True, timeout=10).stdout


def about_slice():
    return dict(line.split("=", 1) for line in systemctl("show", SLICE).splitlines())


def listed(path):
    """Linux lists CPUs like `0-3,8`."""
    ends = [part.split("-") for part in path.read_text().strip().split(",")]
    return tuple(cpu for part in ends for cpu in range(int(part[0]), int(part[-1]) + 1))


@cache
def every_cpu():
    return listed(CPUS / "online")


@cache
def half_of_cpus():
    """Whole cores, since the two threads of one slow each other down. The last ones, which are the
    slow ones on a processor that has both."""
    cores = sorted({listed(CPUS / f"cpu{cpu}/topology/thread_siblings_list") for cpu in every_cpu()})
    return tuple(cpu for core in cores[(len(cores) + 1) // 2 :] for cpu in core)


def state():
    """Whether it's on, or `None` where T3 Code has no such slice."""
    try:
        slice = about_slice()
        if slice["ActiveState"] != "active" or not half_of_cpus():
            return None
        return slice["CPUQuotaPerSecUSec"] != "infinity"
    except (OSError, KeyError, subprocess.SubprocessError):
        return None


def turn(on):
    # In a longer period the agents use their time up in one go, and a game misses a frame meanwhile.
    cap, period = (f"{len(half_of_cpus())}00%", "10ms") if on else ("", "")
    systemctl("set-property", "--runtime", SLICE, f"CPUQuota={cap}", f"CPUQuotaPeriodSec={period}")
    place_agents(on)


def keep():
    """Places the agents that started since, and any that a round missed because it changed meanwhile."""
    try:
        on = state()
        if on is not None:
            place_agents(on)
    except (OSError, KeyError, subprocess.SubprocessError):
        pass  # The next round tries again.


def place_agents(on):
    """Leaves one that keeps to CPUs of its own choice there, unless they're in the half to keep free."""
    group = Path("/sys/fs/cgroup") / about_slice()["ControlGroup"].lstrip("/")
    half = set(half_of_cpus())
    for processes in group.rglob("cgroup.procs"):
        for process in skip_gone(processes.read_text, "").split():
            for thread in map(int, skip_gone(lambda: os.listdir(f"/proc/{process}/task"), [])):
                cpus = skip_gone(lambda: os.sched_getaffinity(thread), set())
                if on and not cpus <= half:
                    skip_gone(lambda: os.sched_setaffinity(thread, half))
                elif not on and cpus == half:
                    skip_gone(lambda: os.sched_setaffinity(thread, every_cpu()))


def skip_gone(act, otherwise=None):
    """Processes end while they're listed."""
    try:
        return act()
    except OSError:
        return otherwise
