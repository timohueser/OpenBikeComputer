"""The workers of a Python step of `obc data`: the cores that the step may use, and a process pool that ends with it."""

import os
import sys

# The workers of the largest `pool` of this process: `step_request.metrics` writes it.
largest = 0


def cores():
    """The cores that this process may use."""
    return len(os.sched_getaffinity(0)) if hasattr(os, "sched_getaffinity") else os.cpu_count()


def free_memory():
    """The bytes of memory that this step may take, 0 or more: what is free past a quarter of the machine's memory, as
    other work shares the machine and its memory grows while the step runs, and no more than `OBC_DATA_MEMORY_BYTES`,
    what the steps that run beside it do not reserve."""
    try:
        with open("/proc/meminfo") as meminfo:
            sizes = {line.split(":")[0]: int(line.split()[1]) << 10 for line in meminfo}
        free = sizes["MemAvailable"] - sizes["MemTotal"] // 4
    except (OSError, KeyError):
        return None
    return max(0, min(free, int(os.environ.get("OBC_DATA_MEMORY_BYTES", free))))


def worker_count(memory=1 << 30):
    """One worker for each core that this process can use, and one at most for each `memory` bytes of `free_memory`.
    The default is a GB: the steps that use it have not measured their workers. Their receipts hold `workers` beside
    `peak_rss_bytes` for that."""
    free = free_memory()
    return cores() if free is None else max(1, min(cores(), free // memory))


def end_with(parent):
    """Make this worker end when the bake process `parent` ends, also when a signal kills it."""
    import ctypes
    import signal

    PR_SET_PDEATHSIG = 1
    ctypes.CDLL(None).prctl(PR_SET_PDEATHSIG, signal.SIGKILL)
    if os.getppid() != parent:
        os._exit(1)


def lock():
    """A lock that the workers of a `pool` share."""
    import multiprocessing
    import threading

    return multiprocessing.get_context("fork").Lock() if sys.platform == "linux" else threading.Lock()


def ordered(pool, function, items, ahead):
    """`function` of each of `items` in `pool`, in the order of `items`, with at most `ahead` of them running or
    waiting to be taken, so that a slow item does not hold all the results after it in memory."""
    from collections import deque

    running = deque()
    for item in items:
        running.append(pool.submit(function, item))
        if len(running) == ahead:
            yield running.popleft().result()
    while running:
        yield running.popleft().result()


def pool(workers=None, memory=1 << 30):
    """`workers` processes, by default `worker_count(memory)`, that fork from this process and end with it. A fork is
    not safe on macOS: there the pool runs `workers` threads, by default 4."""
    import multiprocessing
    from concurrent.futures import ProcessPoolExecutor, ThreadPoolExecutor

    global largest
    linux = sys.platform == "linux"
    workers = workers or (worker_count(memory) if linux else 4)
    largest = max(largest, workers)
    if linux:
        return ProcessPoolExecutor(workers, mp_context=multiprocessing.get_context("fork"), initializer=end_with,
                                   initargs=(os.getpid(),))
    return ThreadPoolExecutor(workers)

