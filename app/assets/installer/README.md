# Installer background

The picture behind the icons in the macOS disk image. `scripts/package-dmg.sh` joins both PNGs into one TIFF for `dmgbuild`, and `scripts/dmg/settings.py` sets the window layout.

| File | Use |
| --- | --- |
| `background.html` | Source, 660 × 420 |
| `background.png`, `background@2x.png` | Rendered at 1x and 2x |

- Keep it minimal: the wordmark, two dashed circles for the icons and a dotted arrow. No other text.
- The circles are centered at `(170, 187)` and `(490, 187)`, the same as `icon_locations` in `settings.py`. Change both together.
- Render it with headless Chrome, `--window-size=660,420` and `--force-device-scale-factor=1`, then `2`.
