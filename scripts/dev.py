"""开发运行器：./dev 启动应用，按 R 重新编译并重启，按 Q 退出。"""

import msvcrt
import subprocess
import sys
import time
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
EXE = ROOT / "target" / "debug" / "rsenv.exe"


def kill_running():
    subprocess.run(
        ["taskkill", "/F", "/IM", "rsenv.exe"],
        stdout=subprocess.DEVNULL,
        stderr=subprocess.DEVNULL,
    )


def build() -> bool:
    print("[dev] 正在编译…", flush=True)
    return subprocess.run(["cargo", "build"], cwd=ROOT).returncode == 0


def launch():
    if not EXE.exists():
        return None
    return subprocess.Popen(
        [str(EXE)],
        cwd=ROOT,
        creationflags=subprocess.CREATE_NO_WINDOW,
    )


def stop(child):
    if child is not None and child.poll() is None:
        child.terminate()
        try:
            child.wait(timeout=3)
        except subprocess.TimeoutExpired:
            child.kill()
    kill_running()


def restart(child):
    stop(child)
    if not build():
        print("[dev] 编译失败，修正后按 R 重试", flush=True)
        return None
    return launch()


def main():
    if hasattr(sys.stdout, "reconfigure"):
        sys.stdout.reconfigure(encoding="utf-8", errors="replace")
    print("[dev] 按 R 重新编译并重启，按 Q 退出", flush=True)
    try:
        console = bool(msvcrt.kbhit())
    except OSError:
        console = False
        print("[dev] 当前终端不支持单键输入，请按 R 或 Q 后回车", flush=True)
    stop(None)
    ok = build()
    child = launch() if ok else None
    try:
        while True:
            if console:
                if msvcrt.kbhit():
                    key = msvcrt.getwch()
                elif child is not None and child.poll() is not None:
                    print(
                        f"[dev] 应用已退出（代码 {child.returncode}），按 R 重新启动，按 Q 退出",
                        flush=True,
                    )
                    child = None
                    continue
                else:
                    time.sleep(0.05)
                    continue
            else:
                line = sys.stdin.readline()
                if not line:
                    break
                key = line.strip()[:1]
            if key in ("q", "Q", "\x03"):
                break
            if key in ("r", "R"):
                child = restart(child)
    except KeyboardInterrupt:
        pass
    finally:
        stop(child)


if __name__ == "__main__":
    main()
