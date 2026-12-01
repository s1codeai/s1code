# 服务商标志

单路径图标，只用来标识 Agent 或模型属于哪家服务商。路径取自 [Simple Icons](https://simpleicons.org) 13.21.0（CC0），其图标均来自各厂商自己的品牌资源：

| 文件 | 标志 | 厂商来源 |
| :--- | :--- | :--- |
| `claude.svg` | Claude | https://claude.ai |
| `openai.svg` | OpenAI | https://openai.com/brand |
| `gemini.svg` | Google Gemini | https://gemini.google.com |

这些标志仍是其所有者的商标。文件以黑色绘制，由 `src/ui/AgentLogo.tsx` 用 `tint-*` 令牌类重新着色：品牌色是 `theme.json` 里的 `brand-*` 令牌，单色的 OpenAI 标志使用墨色，以便在深色模式下可用。
