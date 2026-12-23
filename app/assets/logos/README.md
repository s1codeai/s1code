# 服务商标志

图标用于标识模型或服务商。单色矢量路径取自 [Simple Icons](https://simpleicons.org) 13.21.0（CC0），其图标均来自各厂商自己的品牌资源：

| 文件 | 标志 | 厂商来源 |
| :--- | :--- | :--- |
| `claude.svg` | Claude | https://claude.ai |
| `openai.svg` | OpenAI | https://openai.com/brand |
| `gemini-mono.svg` | 四角星（Gemini / Antigravity 单色标记） | 本项目按四角星形状自行绘制 |
| `gemini.png` | Google Gemini | [Gemini 官方图标](https://www.gstatic.com/lamda/images/gemini_sparkle_4g_512_lt_f94943af3be039176192d.png) |
| `deepseek.svg` | DeepSeek | `@deepseek-ai/dsh-web-frontend` 内置图标（https://www.deepseek.com） |
| `grok.svg` | Grok Build | Grok Build 立方体标志（https://docs.grok.com/build/overview），缩放到 24 网格 |
| `pi.svg` / `pi-mono.svg` | pi | `@earendil-works/pi-coding-agent` 4×4 像素徽标及对应单色版 |
| `github.svg` | GitHub | https://github.com/logos |
| `opencode.svg` | OpenCode | OpenCode `logo-mark`（https://opencode.ai/brand） |

这些标志仍是其所有者的商标。`Gemini` 使用官网提供的彩色图像，`pi` 使用三色矢量图。单色标志由 `src/ui/AgentLogo.tsx` 用 `tint-*` 令牌类重新着色：品牌色是 `theme.json` 里的 `brand-*` 令牌，单色的 OpenAI、Grok Build 与 OpenCode 标志使用墨色，以便在深色模式下可用。`AgentLogo` 的 `mono` 变体把所有标志改用墨色或 `destructive` 角色着色；位图与多色图在单色变体下改用对应的 `*-mono.svg`。
