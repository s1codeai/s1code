# 安装界面

macOS DMG 打开后窗口里的背景图。`scripts/package-dmg.sh` 把两张 PNG 合成多分辨率 TIFF 交给 `dmgbuild`，窗口布局在 `scripts/dmg/settings.py`。

| 文件 | 用途 |
| --- | --- |
| `background.html` | 源文件，660 × 420 |
| `background.png` / `background@2x.png` | 渲染结果，1x 与 2x |

- 保持极简：左上角字标，两个虚线圆是图标落点，中间一条点线箭头，不放其他文字。
- 两个圆心是 `(170, 187)` 与 `(490, 187)`，和 `settings.py` 的 `icon_locations` 对齐；改动任意一边要同步另一边。
- 重新渲染：用无头 Chrome 以 `--window-size=660,420` 分别按 `--force-device-scale-factor=1` 与 `2` 截图。
