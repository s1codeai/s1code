# 图标

单色 SVG 母版：本目录是 16 网格母版，`micro/` 是跟在文字后的 12 网格微型母版。全部为本项目自有资源，许可与仓库一致。

- 设计语言、数值与流程见 `docs/ICONS.md`，新增或修改图标按 `.agents/skills/design-icon` 执行。
- `icons.toml` 是唯一的注册表：名字、含义、分组、是否有微型母版。`app/src/ui/icons.ts` 与 `docs/icons/index.html` 由 `cargo xtask icons` 从它生成，不要手改。
- 颜色只写 `black` 与 `none`，由 `app/src/ui/Icon.tsx` 用 `tint-*` 令牌类重新着色。
- `cargo xtask check-icons` 检查格式、安全边距、居中、像素相位、注册表一致性与引用情况；`cargo xtask icons sheet` 生成可直接查看的 PNG 联系表。
