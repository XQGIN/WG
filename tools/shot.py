"""界面截图辅助：启动应用、按进程定位主窗口、截取窗口区域后关闭。

仅用于验收截图，不属于应用本身。

用法：
    python tools/shot.py <exe> <输出.png> [等待秒数]
"""

import ctypes
import subprocess
import sys
import time
from ctypes import wintypes

from PIL import ImageGrab

user32 = ctypes.windll.user32

WNDENUMPROC = ctypes.WINFUNCTYPE(
    wintypes.BOOL, wintypes.HWND, wintypes.LPARAM
)


def find_window_by_pid(pid: int):
    """返回该进程第一个可见且有面积的顶层窗口句柄。"""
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
    """物理像素 / 虚拟像素。

    本进程未声明 DPI 感知，GetWindowRect 工作在系统虚拟化坐标系中；
    而 ImageGrab 截到的是物理像素，必须换算。
    """
    virtual = user32.GetSystemMetrics(0)
    physical = ImageGrab.grab().size[0]
    return physical / virtual if virtual > 0 else 1.0


def main() -> int:
    if len(sys.argv) < 3:
        print(__doc__)
        return 2
    exe, out = sys.argv[1], sys.argv[2]
    wait = float(sys.argv[3]) if len(sys.argv) > 3 else 6.0

    proc = subprocess.Popen([exe])
    try:
        deadline = time.time() + wait
        hit = None
        while time.time() < deadline:
            hit = find_window_by_pid(proc.pid)
            if hit:
                break
            time.sleep(0.25)
        if not hit:
            print("未找到应用窗口")
            return 1
        # 等首帧绘制完成
        time.sleep(2.0)
        hit = find_window_by_pid(proc.pid) or hit
        hwnd, rect = hit
        # 截图是抓屏幕区域：窗口不在前景就会截到别的窗口。
        user32.SetForegroundWindow(hwnd)
        time.sleep(0.6)
        scale = dpi_scale()
        box = tuple(int(round(v * scale)) for v in (rect.left, rect.top, rect.right, rect.bottom))
        ImageGrab.grab(bbox=box).save(out)
        print(f"已保存 {out}（窗口 {rect}，缩放 {scale:.2f}）")
        return 0
    finally:
        proc.terminate()
        try:
            proc.wait(timeout=5)
        except subprocess.TimeoutExpired:
            proc.kill()


if __name__ == "__main__":
    raise SystemExit(main())
