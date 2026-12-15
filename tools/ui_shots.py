"""界面截图辅助：启动应用、按窗口相对坐标点击、截屏。

仅用于阶段 4 的验收截图，不属于应用本身。
坐标全部相对窗口左上角计算，因此窗口位置变化不影响结果。
"""

import ctypes
import os
import subprocess
import sys
import time
from ctypes import wintypes

from PIL import ImageGrab

EXE = r"D:\programs\wallhaven_downloader\rust\target\release\wallhaven-downloader.exe"
ROOT = r"D:\programs\wallhaven_downloader\wallhaven_downloader"
OUT = r"D:\programs\wallhaven_downloader\rust\docs"
TITLE = "Wallhaven Go"

user32 = ctypes.windll.user32

# —— 相对窗口的偏移（逻辑像素；GetWindowRect 在 DPI 未感知进程中返回逻辑坐标）——
# 新顶栏布局：标识 | 状态 | 搜索框 | 新建下载 | 停止 | 设置 | 主题（窗口含标题栏约 30px）
OFF_NEW = (960, 56)
OFF_STOP = (1062, 56)
OFF_SETTINGS = (1148, 56)
OFF_THEME = (1232, 56)
OFF_START_PAGE = (141, 440)
OFF_PAGE_COUNT = (308, 440)
OFF_START_BTN = (46, 752)


def window_origin():
    """返回窗口左上角物理坐标。"""
    hwnd = user32.FindWindowW(None, TITLE)
    if not hwnd:
        raise RuntimeError(f"未找到窗口: {TITLE}")
    rect = wintypes.RECT()
    user32.GetWindowRect(hwnd, ctypes.byref(rect))
    return rect.left, rect.top, rect.right, rect.bottom


def click_offset(dx: int, dy: int, from_right: bool = False) -> None:
    left, top, right, _ = window_origin()
    x = (right + dx) if from_right else (left + dx)
    y = top + dy
    user32.SetCursorPos(x, y)
    time.sleep(0.15)
    user32.mouse_event(0x0002, 0, 0, 0, 0)
    time.sleep(0.05)
    user32.mouse_event(0x0004, 0, 0, 0, 0)
    time.sleep(0.4)


def dpi_scale() -> float:
    """物理像素 / 虚拟像素。

    本脚本进程未声明 DPI 感知，GetWindowRect、GetSystemMetrics、SetCursorPos
    都工作在系统虚拟化坐标系中；而 ImageGrab 截到的是物理像素。
    """
    SM_CXSCREEN = 0
    virtual = user32.GetSystemMetrics(SM_CXSCREEN)
    physical = ImageGrab.grab().size[0]
    if virtual <= 0:
        return 1.0
    return physical / virtual


def to_virtual(x: int, y: int) -> tuple[int, int]:
    scale = dpi_scale()
    return int(round(x / scale)), int(round(y / scale))


def find_primary_button():
    """按强调色定位「开始下载」按钮中心。

    浅色主题下主按钮背景为 #1f6feb。扫描屏幕左下区域，
    取匹配像素的包围盒中心，避免依赖固定坐标。
    """
    im = ImageGrab.grab().convert("RGB")
    w, h = im.size
    px = im.load()
    target = (31, 111, 235)
    xs, ys = [], []
    # 主按钮位于顶栏右侧（逻辑 y 0-48 -> 物理 0-96）
    for y in range(10, 100, 2):
        for x in range(int(w * 0.45), w, 2):
            r, g, b = px[x, y]
            if abs(r - target[0]) < 26 and abs(g - target[1]) < 26 and abs(b - target[2]) < 26:
                xs.append(x)
                ys.append(y)
    if len(xs) < 500:
        raise RuntimeError(f"强调色像素过少（{len(xs)}），窗口可能未就绪")

    # 按 40px 纵向分桶，取像素最密集的一桶（避开任务栏等零散高亮）
    buckets: dict[int, list[tuple[int, int]]] = {}
    for x, y in zip(xs, ys):
        buckets.setdefault(y // 40, []).append((x, y))
    best = max(buckets.values(), key=len)
    bx = [p[0] for p in best]
    by = [p[1] for p in best]
    cx = (min(bx) + max(bx)) // 2
    cy = (min(by) + max(by)) // 2
    sel = best
    vx, vy = to_virtual(cx, cy)
    print(f"  物理 ({cx}, {cy}) -> 虚拟 ({vx}, {vy})，缩放 {dpi_scale():.2f}")
    print(f"  定位到主按钮: ({cx}, {cy})，像素数 {len(sel)}")
    return cx, cy


def find_selected_chip():
    """在筛选栏区域定位「选中态」chip（强调色填充）的中心。

    选中态 chip 背景为强调色 #1f6feb；未选中为表面色。
    """
    im = ImageGrab.grab().convert("RGB")
    w, h = im.size
    px = im.load()
    target = (31, 111, 235)
    xs, ys = [], []
    # 筛选栏位于顶栏之下：逻辑 y 约 48-156 -> 物理 96-312
    for y in range(96, 320, 2):
        for x in range(0, int(w * 0.35), 2):
            r, g, b = px[x, y]
            if abs(r - target[0]) < 26 and abs(g - target[1]) < 26 and abs(b - target[2]) < 26:
                xs.append(x)
                ys.append(y)
    if len(xs) < 200:
        raise RuntimeError(f"未找到选中态 chip（像素 {len(xs)}）")
    buckets: dict[int, list[tuple[int, int]]] = {}
    for x, y in zip(xs, ys):
        buckets.setdefault(y // 40, []).append((x, y))
    best = max(buckets.values(), key=len)
    bx = [p[0] for p in best]
    by = [p[1] for p in best]
    cx = (min(bx) + max(bx)) // 2
    cy = (min(by) + max(by)) // 2
    print(f"  选中态 chip 物理中心 ({cx}, {cy})，像素 {len(best)}")
    return cx, cy


def click_physical(cx: int, cy: int, times: int = 1) -> None:
    """单击指定物理坐标。

    注意：对切换型控件必须只点一次——连点两次会相互抵消。
    """
    vx, vy = to_virtual(cx, cy)
    for _ in range(times):
        user32.SetCursorPos(vx, vy)
        time.sleep(0.25)
        user32.mouse_event(0x0002, 0, 0, 0, 0)
        time.sleep(0.06)
        user32.mouse_event(0x0004, 0, 0, 0, 0)
        time.sleep(0.8)


SETTINGS_TITLE = "设置"


def settings_origin():
    hwnd = user32.FindWindowW(None, SETTINGS_TITLE)
    if not hwnd:
        raise RuntimeError("未找到设置窗口")
    rect = wintypes.RECT()
    user32.GetWindowRect(hwnd, ctypes.byref(rect))
    return rect.left, rect.top, rect.right, rect.bottom


def click_settings_nav(index: int) -> None:
    """点击设置窗口左侧导航的第 index 项（0 基）。"""
    left, top, _, _ = settings_origin()
    # 实测：首项中心距窗口顶 96，项间距 43
    y = top + 96 + index * 43
    x = left + 60
    user32.SetCursorPos(x, y)
    time.sleep(0.25)
    user32.mouse_event(0x0002, 0, 0, 0, 0)
    time.sleep(0.06)
    user32.mouse_event(0x0004, 0, 0, 0, 0)
    time.sleep(0.9)


def shot(name: str) -> None:
    ImageGrab.grab().save(os.path.join(OUT, name))
    print(f"  saved {name}")


def make_temp_root() -> str:
    """为「下载中」场景建立临时应用根目录。

    复制 locales，并写入 settings.v2.json，把下载目录指向临时路径，
    避免向用户的真实下载目录写入文件。API Key 从用户 settings.json 读取但不打印。
    """
    import json
    import shutil
    import tempfile

    root = tempfile.mkdtemp(prefix="wallhaven_ui_root_")
    shutil.copytree(os.path.join(ROOT, "locales"), os.path.join(root, "locales"))

    with open(os.path.join(ROOT, "settings.json"), encoding="utf-8") as f:
        legacy = json.load(f)

    dl_dir = os.path.join(root, "downloads")
    os.makedirs(dl_dir, exist_ok=True)

    v2 = {
        "schema_version": 2,
        "general": {"language": "zh_CN", "theme": "浅色",
                    "minimize_to_tray": True, "start_minimized": False},
        "download": {
            "api_key": legacy.get("api_key", ""),
            "download_dir": dl_dir,
            "concurrency": 4,
            "timeout_secs": 60,
            "retry_count": 2,
            "skip_duplicates": True,
            "resume_enabled": True,
            "preview_page_size": 24,
            "show_filename": False,
        },
        "appearance": {"glass_transparency": 200, "corner_radius": 12,
                       "shadow_strength": 40, "blur_strength": 20,
                       "preview_size": "中 (200x200)", "animations_enabled": True,
                       "reduce_motion": False, "performance_mode": False},
        "advanced": {"log_level": "INFO", "debug_mode": False, "nsfw_confirmed": False},
        "filters": {"mode": "latest", "keyword": None, "categories": "111",
                    "purity": "100", "sorting": "date_added", "order": "desc",
                    "top_range": None,
                    "resolution": {"mode": "any", "values": []},
                    "ratios": {"code": "any", "custom": []},
                    "colors": [], "start_page": 1, "page_count": 1},
    }
    with open(os.path.join(root, "settings.v2.json"), "w", encoding="utf-8") as f:
        json.dump(v2, f, ensure_ascii=False, indent=2)
    print(f"  临时根目录: {root}")
    print(f"  临时下载目录: {dl_dir}")
    return root


def move_window_to_origin() -> None:
    """把窗口移到屏幕左上角。

    窗口逻辑尺寸约 1293x836，在 200% DPI 下物理高度约 1672；
    若窗口顶部偏下，底部按钮会落在屏幕之外导致点击无效。
    """
    hwnd = user32.FindWindowW(None, TITLE)
    if not hwnd:
        return
    SWP_NOSIZE = 0x0001
    SWP_NOZORDER = 0x0004
    user32.SetWindowPos(hwnd, 0, 0, 0, 0, 0, SWP_NOSIZE | SWP_NOZORDER)
    user32.SetForegroundWindow(hwnd)
    user32.BringWindowToTop(hwnd)
    time.sleep(1.0)


APP_LOG = os.path.join(OUT, "app_run.log")


def launch(root: str = ROOT) -> subprocess.Popen:
    env = dict(os.environ)
    env["WALLHAVEN_APP_ROOT"] = root
    env["WALLHAVEN_LOG"] = "info,wallhaven_core=debug"
    log = open(APP_LOG, "w", encoding="utf-8", errors="replace")
    proc = subprocess.Popen([EXE], env=env, stdout=log, stderr=subprocess.STDOUT)
    time.sleep(7)
    move_window_to_origin()
    return proc


def kill_all() -> None:
    subprocess.run(["taskkill", "/F", "/IM", "wallhaven-downloader.exe"], capture_output=True)
    time.sleep(1)


def type_key(vk: int) -> None:
    user32.keybd_event(vk, 0, 0, 0)
    time.sleep(0.03)
    user32.keybd_event(vk, 0, 0x0002, 0)
    time.sleep(0.05)


def main() -> None:
    scenario = sys.argv[1] if len(sys.argv) > 1 else "theme_settings"
    kill_all()
    root = make_temp_root() if scenario in ("downloading", "error_state") else ROOT
    proc = launch(root)
    try:
        print("窗口:", window_origin())
        if scenario == "theme_settings":
            print("== 浅色主界面 ==")
            shot("shot_01_main_light.png")

            print("== 深色主界面 ==")
            click_offset(*OFF_THEME)
            time.sleep(1.2)
            shot("shot_02_main_dark.png")

            print("== 设置窗口 ==")
            click_offset(*OFF_SETTINGS)
            time.sleep(2.5)
            shot("shot_03_settings_general.png")

        elif scenario == "error_state":
            print("== 错误态：起始页非法 ==")
            # 全选后输入 0
            click_offset(*OFF_START_PAGE)
            time.sleep(0.3)
            user32.keybd_event(0x11, 0, 0, 0)      # Ctrl down
            user32.keybd_event(0x41, 0, 0, 0)      # A
            user32.keybd_event(0x41, 0, 0x0002, 0)
            user32.keybd_event(0x11, 0, 0x0002, 0) # Ctrl up
            time.sleep(0.3)
            type_key(0x30)  # '0'
            time.sleep(1.5)
            shot("shot_05_error_invalid_page.png")

        elif scenario == "downloading":
            print("== 下载中 ==")
            cx, cy = find_primary_button()
            cx, cy = to_virtual(cx, cy)
            # 第一次点击仅用于聚焦窗口，第二次才真正触发控件
            for _ in range(2):
                user32.SetCursorPos(cx, cy)
                time.sleep(0.25)
                user32.mouse_event(0x0002, 0, 0, 0, 0)
                time.sleep(0.06)
                user32.mouse_event(0x0004, 0, 0, 0, 0)
                time.sleep(0.8)
            time.sleep(9)
            shot("shot_04_downloading.png")
            time.sleep(25)
            shot("shot_06_completed.png")
            print("== 点击首行，打开详情面板 ==")
            click_physical(1250, 362)
            time.sleep(1.5)
            shot("shot_09_detail.png")
        elif scenario == "new_dialog":
            print("== 主界面 ==")
            shot("shot_01_main_light.png")
            print("== 打开「新建下载」对话框 ==")
            click_offset(*OFF_NEW)
            time.sleep(1.5)
            shot("shot_12_new_download.png")

        elif scenario == "settings_appearance":
            print("== 打开设置 ==")
            # 点击可能因窗口未聚焦而丢失，重试直到设置窗口出现
            opened = False
            for attempt in range(5):
                click_offset(*OFF_SETTINGS)
                time.sleep(1.5)
                if user32.FindWindowW(None, SETTINGS_TITLE):
                    opened = True
                    print(f"  设置窗口已打开（第 {attempt + 1} 次尝试）")
                    break
            if not opened:
                raise RuntimeError("设置窗口未能打开")
            time.sleep(1.0)
            print("== 切换到「外观」 ==")
            click_settings_nav(2)
            shot("shot_10_settings_appearance.png")
            print("== 切换配色方案为「绿」 ==")
            left, top, _, _ = settings_origin()
            # 第 8 个色块（绿），相对设置窗口左上角的实测偏移
            user32.SetCursorPos(left + 652, top + 85)
            time.sleep(0.25)
            user32.mouse_event(0x0002, 0, 0, 0, 0)
            time.sleep(0.06)
            user32.mouse_event(0x0004, 0, 0, 0, 0)
            time.sleep(1.2)
            shot("shot_11_scheme_green.png")

        elif scenario == "chip_click":
            print("== chip 点击前 ==")
            shot("shot_07_chip_before.png")
            cx, cy = find_selected_chip()
            print("== 点击选中态 chip（应取消选中）==")
            click_physical(cx, cy)
            time.sleep(1.5)
            shot("shot_08_chip_after.png")

        else:
            print(f"未知场景: {scenario}")
    finally:
        proc.terminate()
        time.sleep(1)
        kill_all()
        print("--- 应用输出 ---")
        try:
            with open(APP_LOG, encoding="utf-8", errors="replace") as f:
                print(f.read()[-3000:])
        except OSError as exc:
            print("读取日志失败:", exc)


if __name__ == "__main__":
    main()
