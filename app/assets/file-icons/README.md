# 文件类型图标

文件旁的彩色图标取自 [Catppuccin Icons](https://github.com/catppuccin/vscode-icons)（MIT，许可证见同目录 `LICENSE`），用在消息与输入框里的文件提及、`@` 提及候选、工作台文件树、改动列表与文件标签页；过程行保留类型图标。文件夹仍用 s1code 自己的 `folder` 图标。

`catppuccin.json` 由 `scripts/file-icons.mjs` 从上游仓库生成，不手改：只收文件图标（不收文件夹图标），形状只存一份，颜色写成 `{peach}` 这类占位符，运行时由 `src/ui/FileIcon.tsx` 按当前浅色或深色外观换成 Latte 或 Mocha 调色板。文件名先按完整文件名匹配，再从最长的复合扩展名（`spec.ts`、`d.ts`）往短里匹配，都没有时用通用文件图标。

更新时先浅克隆上游仓库，再运行 `node scripts/file-icons.mjs <克隆目录>`；生成文件记录了上游版本与提交。
