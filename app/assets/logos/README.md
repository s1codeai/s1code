# Provider logos

Single-path marks used only to identify which provider an agent or model belongs to. The paths come from [Simple Icons](https://simpleicons.org) 13.21.0 (CC0), which takes each mark from the vendor's own brand resources:

| File | Mark | Vendor source |
| :--- | :--- | :--- |
| `claude.svg` | Claude | https://claude.ai |
| `openai.svg` | OpenAI | https://openai.com/brand |
| `gemini.svg` | Google Gemini | https://gemini.google.com |

The marks remain trademarks of their owners. Files are drawn in black and recolored by `src/ui/AgentLogo.tsx` with `tint-*` token classes: brand colors are the `brand-*` tokens in `theme.json`, and the monochrome OpenAI mark takes the ink color so it works in dark mode.
