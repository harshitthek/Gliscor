"""Compare packaged executables and check Preview under WebKitGTK."""

import json
import os
import re
import signal
import subprocess
import sys
import time
from contextlib import ExitStack, suppress
from pathlib import Path
from urllib.error import HTTPError, URLError
from urllib.request import Request, urlopen


def compare_packages(deb: bytes, rpm: bytes) -> None:
    # Tauri patches one bundle token per executable. Other copies may be
    # constants in the runtime, so match the changed token at the same offset.
    rpm_tag = b"__TAURI_BUNDLE_TYPE_VAR_RPM"
    for marker in re.finditer(b"__TAURI_BUNDLE_TYPE_VAR_DEB", deb):
        if rpm.startswith(rpm_tag, marker.start()):
            left, right = memoryview(deb), memoryview(rpm)
            if (
                left[: marker.start()] == right[: marker.start()]
                and left[marker.end() :] == right[marker.end() :]
            ):
                return
            raise ValueError("Package executables differ outside the Tauri bundle marker")
    raise ValueError("Expected matching Tauri DEB and RPM marker positions")


def driver(method, path, data=None):
    request = Request(
        "http://127.0.0.1:4444" + path,
        method=method,
        data=None if data is None else json.dumps(data).encode(),
        headers={"Content-Type": "application/json"},
    )
    try:
        with urlopen(request, timeout=30) as response:
            return json.load(response)["value"]
    except HTTPError as error:
        raise RuntimeError(error.read().decode()) from error


def wait_for(check, description):
    deadline = time.monotonic() + 15
    while time.monotonic() < deadline:
        if result := check():
            return result
        time.sleep(0.1)
    raise TimeoutError(description)


def descendants(parent: int, proc: Path) -> set[int]:
    processes = {parent}
    pending = [parent]
    while pending:
        process = proc / str(pending.pop())
        for children in process.glob("task/*/children"):
            try:
                for child in map(int, children.read_text().split()):
                    if child not in processes:
                        processes.add(child)
                        pending.append(child)
            except (FileNotFoundError, ProcessLookupError):
                continue  # Threads can exit between enumeration and read.
    return processes - {parent}


def process_role(process: Path) -> str:
    # Linux may truncate comm to 15 bytes. Never print arbitrary names or command lines.
    try:
        name = (process / "comm").read_bytes().strip().lower()
    except (FileNotFoundError, PermissionError, ProcessLookupError):
        return "unknown"
    if name in (b"gliscor", b".gliscor-wrappe", b"gliscor-wrapped"):
        return "app"
    for role in ("web", "network", "gpu"):
        if name.startswith(b"webkit" + role.encode()):
            return role
    return "other"


def report_usage(parent: int, label: str, proc: Path = Path("/proc")) -> set[int]:
    processes = descendants(parent, proc)
    samples = []
    total = 0
    for pid in sorted(processes):
        process = proc / str(pid)
        try:
            for fd in (process / "fd").iterdir():
                try:
                    if str(fd.readlink()).startswith("/dev/input/"):
                        raise RuntimeError(f"Unexpected input device on {fd}")
                except FileNotFoundError:
                    continue  # A single closed descriptor must not skip the memory sample.
        except (FileNotFoundError, PermissionError, ProcessLookupError) as error:
            print("Incomplete descriptor check", error)
        try:
            fields = {}
            for line in (process / "smaps_rollup").read_text().splitlines():
                key, _, value = line.partition(":")
                if key in ("Pss", "Pss_Anon", "Pss_File", "Pss_Shmem"):
                    fields[key] = int(value.split()[0])
            if "Pss" in fields:
                total += fields["Pss"]
                samples.append({"role": process_role(process), **fields})
            else:
                print(f"No PSS field for {pid}")
        except (FileNotFoundError, PermissionError, ProcessLookupError) as error:
            print("Incomplete process sample", error)
    if not samples:
        raise RuntimeError("No process memory sample")
    print(f"{label} PSS {total / 1024:.1f} MiB, sampled {len(samples)}/{len(processes)} processes")
    # Keep integer KiB values for comparisons. The breakdown is already included in Pss.
    profile = {"phase": label, "expected": len(processes), "samples_kib": samples}
    print("GLISCOR_MEMORY", json.dumps(profile, separators=(",", ":")), flush=True)
    return processes


def check_exit(parent: int, observed: set[int], proc: Path = Path("/proc")) -> None:
    # Include helpers that were reparented when the window closed.
    for _ in range(100):
        observed.update(descendants(parent, proc))
        remaining = {pid for pid in observed if (proc / str(pid)).exists()}
        if not remaining:
            print("No observed Gliscor or WebKit processes remain")
            return
        time.sleep(0.1)
    raise RuntimeError(f"Processes still present after closing Preview: {sorted(remaining)}")


def click(session: str, selector: str) -> None:
    # Element Click uses the driver's hit test. A DOM click can bypass a hidden or covered control.
    element = driver("POST", session + "/element", {"using": "css selector", "value": selector})
    handle = element["element-6066-11e4-a52e-4f735466cecf"]
    driver("POST", f"{session}/element/{handle}/click", {})


def set_viewport(session: str, width: int, height: int) -> None:
    # WebDriver sizes the outer window. GTK decorations can reduce the space
    # available to the webview. Only the content size counts for this check.
    target = [width, height]
    request = {"width": width, "height": height}
    measure = {"script": "return [innerWidth, innerHeight]", "args": []}
    for _ in range(3):
        rect = driver("POST", session + "/window/rect", request)
        for _ in range(50):
            actual = driver("POST", session + "/execute/sync", measure)
            if actual == target:
                return
            time.sleep(0.1)
        print(f"WebKit viewport {actual}, requested {request}, window {rect}", flush=True)
        if min(actual) <= 0:
            continue
        request = {
            "width": max(width, request["width"] + width - actual[0]),
            "height": max(height, request["height"] + height - actual[1]),
        }
    raise TimeoutError(f"Expected WebKit viewport {target}, got {actual} in window {rect}")


def check_preview(session: str, parent: int, *, repeat: bool = False) -> set[int]:
    def execute(script):
        return driver("POST", session + "/execute/sync", {"script": script, "args": []})

    wait_for(
        lambda: execute("return document.querySelector('.status')?.textContent === 'Simulated Preview'"),
        "The Linux window did not load the replay UI",
    )
    levels = """
        if (document.querySelector('header .key').disabled || document.querySelector('.contact')) return null;
        return [...document.querySelectorAll('.channel output')].map(el => el.textContent);
    """
    if execute(levels) != ["50%", "50%"]:
        raise RuntimeError("Expected both simulated levels to start at 50%")
    time.sleep(2)
    observed = report_usage(parent, "Fresh launch")
    start = time.monotonic()
    for index in range(100 if repeat else 50):
        # Alternate targets so a lost click cannot pass with the previous result.
        expected = 20 if index % 2 else 80
        if index:
            click(session, ".direction input")
        if index < 3:
            # Return to the original dimensions before comparing memory.
            width, height = (640, 490) if index == 1 else (920, 630)
            set_viewport(session, width, height)
        ready = execute("""
          const play = document.querySelector('header .key');
          const rect = play.getBoundingClientRect();
          const hit = document.elementFromPoint(rect.left + rect.width / 2, rect.top + rect.height / 2);
          const live = !!document.querySelector('.mode, [aria-label="Windows settings"]');
          const opacity = getComputedStyle(play).opacity;
          const { scrollWidth } = document.documentElement;
          if (!play.disabled && !live && play.contains(hit) && opacity !== '0' &&
              rect.left >= 0 && rect.top >= 0 && rect.right <= innerWidth &&
              rect.bottom <= innerHeight && scrollWidth <= innerWidth) return true;
          return {
            viewport: [innerWidth, innerHeight, devicePixelRatio], scrollWidth,
            button: [rect.left, rect.top, rect.right, rect.bottom],
            disabled: play.disabled, opacity, hit: hit?.tagName, inside: play.contains(hit), live
          };
        """)
        if ready is not True:
            raise RuntimeError(f"Replay is inaccessible or Live is exposed: {ready}")
        click(session, "header .key")
        wait_for(
            lambda: execute(levels) == [f"{expected}%", "50%"],
            f"Replay {index + 1} did not finish at {expected}% and 50% with the contact cleared",
        )
        if index < 2:
            print(f"Replay passed at {width} by {height}")
        count = index + 1
        if count in (1, 2, 3, 10, 25, 75):
            # Sample between gestures. Exclude the time spent walking procfs.
            before = time.monotonic()
            observed |= report_usage(parent, f"Replay {count}")
            start += time.monotonic() - before
        if count % 50 == 0:
            print(f"50 replays in {time.monotonic() - start:.1f}s including driver and resize time")
            time.sleep(2)
            observed |= report_usage(parent, f"After {count} swipes")
            start = time.monotonic()
    time.sleep(10)
    observed |= report_usage(parent, "Idle 12s")
    # Exercise native discovery, without selecting a device or printing any device names.
    click(session, 'footer [aria-haspopup="dialog"]')
    wait_for(
        lambda: execute("""
          const dialog = document.querySelector('dialog[open][aria-labelledby="pad-title"]');
          return !!dialog && (!!dialog.querySelector('.pad-choices button') ||
            dialog.textContent.includes('No compatible touchpad'));
        """),
        "Linux touchpad discovery did not finish",
    )
    click(session, '[aria-label="Cancel selection"]')
    wait_for(
        lambda: execute(
            "return !document.querySelector('dialog[open]') && !document.querySelector('header .key').disabled"
        ),
        "Replay unavailable after closing the picker",
    )
    return observed


def check_native_close(binary: Path) -> None:
    if sys.platform != "linux":
        raise RuntimeError("The native window check requires Linux")
    # The driver can kill its application when the last window closes. Start a
    # separate process and require it to exit cleanly on a window manager request.
    with subprocess.Popen([str(binary)]) as app, ExitStack() as handles:
        # Keep stable references even if helpers change process groups or the app exits.
        helper_fds: dict[int, int] = {}

        def observe_helpers() -> None:
            for pid in descendants(app.pid, Path("/proc")) - helper_fds.keys():
                with suppress(ProcessLookupError):
                    helper_fds[pid] = os.pidfd_open(pid)
                    handles.callback(os.close, helper_fds[pid])

        def window_id() -> str | None:
            if app.poll() is not None:
                raise RuntimeError(f"Preview exited before the close request: {app.returncode}")
            listing = subprocess.run(["wmctrl", "-lp"], capture_output=True, text=True, timeout=5)
            if listing.returncode:
                return None  # An empty X display may not have a client list yet.
            for row in listing.stdout.splitlines():
                fields = row.split(maxsplit=4)
                if len(fields) == 5 and fields[2] == str(app.pid) and fields[4] == "Gliscor":
                    return fields[0]
            return None

        try:
            window = wait_for(window_id, "Could not find the Gliscor window for the launched process")
            observe_helpers()
            subprocess.run(["wmctrl", "-i", "-c", window], check=True, timeout=5)
            status = app.wait(timeout=10)
            if status != 0:
                raise RuntimeError(f"Gliscor exited with status {status} after a normal close request")
            check_exit(app.pid, set(helper_fds))
            print("Standalone Preview exited normally")
        except BaseException:
            # Catch helpers started while waiting for a window or a close reply.
            if app.poll() is None:
                try:
                    observe_helpers()
                finally:
                    app.kill()
            for fd in helper_fds.values():
                with suppress(ProcessLookupError):
                    signal.pidfd_send_signal(fd, signal.SIGKILL)
            raise


def main(binary: Path, *, repeat: bool = False) -> None:
    # Path("./gliscor") loses the prefix. Avoid a PATH lookup on the standalone run.
    binary = binary.resolve(strict=True)

    def ready():
        if process.poll() is not None:
            raise RuntimeError("WebKitWebDriver exited")
        try:
            return driver("GET", "/status")["ready"]
        except URLError:
            return False

    process = subprocess.Popen(
        ["WebKitWebDriver", "--host=127.0.0.1", "--port=4444"],
        env={**os.environ, "TAURI_WEBVIEW_AUTOMATION": "true"},
    )
    try:
        wait_for(ready, "WebKitWebDriver did not start")
        result = driver(
            "POST",
            "/session",
            {
                "capabilities": {
                    "alwaysMatch": {"webkitgtk:browserOptions": {"binary": str(binary), "args": []}}
                }
            },
        )
        session = "/session/" + result["sessionId"]
        try:
            observed = check_preview(session, process.pid, repeat=repeat)
        finally:
            driver("DELETE", session)
        check_exit(process.pid, observed)
    finally:
        process.terminate()
        process.wait(timeout=10)

    # Start the window manager only after the exact-size WebDriver checks.
    with subprocess.Popen(["openbox", "--sm-disable"]) as manager:
        try:

            def ready_wm() -> bool:
                if manager.poll() is not None:
                    raise RuntimeError("Openbox failed to start")
                return subprocess.run(["wmctrl", "-m"], capture_output=True, timeout=5).returncode == 0

            wait_for(ready_wm, "Openbox did not become ready")
            check_native_close(binary)
        finally:
            manager.terminate()
            manager.wait(timeout=10)


if __name__ == "__main__":
    if len(sys.argv) == 4 and sys.argv[1] == "--compare-packages":
        compare_packages(Path(sys.argv[2]).read_bytes(), Path(sys.argv[3]).read_bytes())
    elif len(sys.argv) == 2:
        main(Path(sys.argv[1]))
    elif len(sys.argv) == 3 and sys.argv[1] == "--repeat":
        main(Path(sys.argv[2]), repeat=True)
    else:
        sys.exit("Usage: linux_preview.py [--repeat] BINARY | --compare-packages DEB_BINARY RPM_BINARY")
