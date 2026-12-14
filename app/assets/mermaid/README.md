# Mermaid 运行库

`mermaid.tiny.txt` 是 [`@mermaid-js/tiny`](https://www.npmjs.com/package/@mermaid-js/tiny) `12.4.0` 的 `dist/mermaid.tiny.js` 原样拷贝（MIT，许可证见同目录 `LICENSE` 与 `THIRD_PARTY_NOTICES`）。应用自己从不执行它：`src/ui/RenderFrame.tsx` 首次显示图表时用 `fetch` 读出文本，内联进沙盒页面，所以图表从不访问 CDN。保存为 `.txt`，是为了不让应用的 lint 与类型检查扫描这个压缩文件。

选精简版而不是完整版（`5.5 MB`）是为了让每个图表沙盒只多 `2.9 MB`；精简版不支持思维导图、架构图与 KaTeX，这些图表渲染失败后回落为代码块。

更新时用 `npm pack @mermaid-js/tiny@<版本>` 取包，替换 `mermaid.tiny.txt`、`LICENSE` 与 `THIRD_PARTY_NOTICES`，并改写上面的版本号。
