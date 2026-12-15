"""界面交互截图：启动应用，按脚本执行点击/按键，逐步截图。

仅用于验收截图，不属于应用本身。

用法：
    python tools/shot_seq.py <exe> <输出前缀> <步骤 JSON>

步骤 JSON 是一个数组，每项形如：
    {"do": "click", "x": 960, "y": 56}      # 相对窗口左上角的逻辑像素
    {"do": "key", "key": "ctrl-a"}
    {"do": "type", "text": "hello"}
    {"do": "wait", "ms": 500}
    {"do": "shot", "name": "dialog"}
    {"do": "resize", "w": 900, "h": 700}
"""

import ctypes
import json
import subprocess
import sys
import time
from ctypes import wintypes

from PIL import ImageGrab

user32 = ctypes.windll.user32

WNDENUMPROC = ctypes.WINFUNCTYPE(wintypes.BOOL, wintypes.HWND, wintypes.LPARAM)


def find_window_by_pid(pid: int):
    found = []

    def callback(hwnd, _lparam):
        if not user32.IsWindowVisible(hwnd):
            return True
        proc_id = wintypes.DWORD()
        user32.GetWindowThreadProcessId(hwnd, ctypes.byref(proc_id))
        if proc_id.value != pid:
            return True
        rect = wintypes.RECT()
        user32.GetWindowRect(hwnd, ctypes.byref(rect))
        if rect.right - rect.left > 200 and rect.bottom - rect.top > 100:
            found.append((hwnd, rect))
        return True

    user32.EnumWindows(WNDENUMPROC(callback), 0)
    return found[0] if found else None


def dpi_scale() -> float:
    virtual = user32.GetSystemMetrics(0)
    physical = ImageGrab.grab().size[0]
    return physical / virtual if virtual > 0 else 1.0


class MOUSEINPUT(ctypes.Structure):
    _fields_ = [
        ("dx", ctypes.c_long),
        ("dy", ctypes.c_long),
        ("mouseData", ctypes.c_ulong),
        ("dwFlags", ctypes.c_ulong),
        ("time", ctypes.c_ulong),
        ("dwExtraInfo", ctypes.POINTER(ctypes.c_ulong)),
    ]


class INPUT(ctypes.Structure):
    class _U(ctypes.Union):
        _fields_ = [("mi", MOUSEINPUT)]

    _fields_ = [("type", ctypes.c_ulong), ("u", _U)]


def send_mouse(flags: int, x: int = 0, y: int = 0) -> None:
    inp = INPUT()
    inp.type = 0
    inp.u.mi.dx = x
    inp.u.mi.dy = y
    inp.u.mi.dwFlags = flags
    user32.SendInput(1, ctypes.byref(inp), ctypes.sizeof(INPUT))


def click(hwnd, rect, x: int, y: int) -> None:
    """用 SendInput 发送绝对坐标的鼠标事件。

    `mouse_event` 在本环境下偶尔送不到 GPUI 的窗口消息循环，改用带
    MOUSEEVENTF_ABSOLUTE 的 SendInput 更可靠。
    """
    user32.SetForegroundWindow(hwnd)
    time.sleep(0.25)
    fg = user32.GetForegroundWindow()
    print(f"  前景窗口: {fg} (目标 {hwnd}) {'✓' if fg == hwnd else '✗ 未获得焦点'}")

    scale = dpi_scale()
    px = int((rect.left + x) * scale)
    py = int((rect.top + y) * scale)
    width = ImageGrab.grab().size[0]
    height = ImageGrab.grab().size[1]
    ax = int(px * 65535 / max(width - 1, 1))
    ay = int(py * 65535 / max(height - 1, 1))

    move = 0x0001 | 0x8000
    send_mouse(move, ax, ay)
    time.sleep(0.15)
    send_mouse(0x0002 | 0x8000, ax, ay)
    time.sleep(0.06)
    send_mouse(0x0004 | 0x8000, ax, ay)
    time.sleep(0.4)


def main() -> int:
    if len(sys.argv) < 4:
        print(__doc__)
        return 2
    exe, prefix, steps = sys.argv[1], sys.argv[2], json.loads(sys.argv[3])

    log = open(prefix + '_app.log', 'w', encoding='utf-8', errors='replace')
    proc = subprocess.Popen([exe], stdout=log, stderr=subprocess.STDOUT)
    try:
        deadline = time.time() + 12
        hit = None
        while time.time() < deadline:
            hit = find_window_by_pid(proc.pid)
            if hit:
                break
            time.sleep(0.25)
        if not hit:
            print("未找到应用窗口")
            return 1
        time.sleep(2.0)

        for step in steps:
            action = step["do"]
            hit = find_window_by_pid(proc.pid) or hit
            hwnd, rect = hit
            if action == "click":
                click(hwnd, rect, step["x"], step["y"])
            elif action == "wait":
                time.sleep(step["ms"] / 1000)
            elif action == "resize":
                user32.MoveWindow(hwnd, rect.left, rect.top, step["w"], step["h"], True)
                time.sleep(0.8)
            elif action == "scroll":
                # 滚轮：delta 为正向下滚
                user32.SetForegroundWindow(hwnd)
                time.sleep(0.2)
                user32.SetCursorPos(rect.left + step.get("x", 640), rect.top + step.get("y", 400))
                time.sleep(0.1)
                for _ in range(step.get("times", 5)):
                    inp = INPUT()
                    inp.type = 0
                    inp.u.mi.mouseData = 0xFFFF_FF88 if step.get("dir", 1) > 0 else 120
                    inp.u.mi.dwFlags = 0x0800
                    user32.SendInput(1, ctypes.byref(inp), ctypes.sizeof(INPUT))
                    time.sleep(0.05)
                time.sleep(0.5)
            elif action == "alive":
                print(f"  进程存活: {proc.poll() is None}")
            elif action == "shot":
                hit = find_window_by_pid(proc.pid) or hit
                _h, rect = hit
                scale = dpi_scale()
                box = tuple(
                    int(round(v * scale))
                    for v in (rect.left, rect.top, rect.right, rect.bottom)
                )
                out = f"{prefix}_{step['name']}.png"
                ImageGrab.grab(bbox=box).save(out)
                print(f"已保存 {out}")
            else:
                print(f"未知步骤: {step}")
        return 0
    finally:
        proc.terminate()
        try:
            proc.wait(timeout=5)
        except subprocess.TimeoutExpired:
            proc.kill()


if __name__ == "__main__":
    raise SystemExit(main())
