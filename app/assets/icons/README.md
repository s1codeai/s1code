# Icons

Monochrome SVG masters made for this project, under the repository's license. This directory holds the 16 grid, `micro/` the 12 grid for marks that trail text, and `picks/` the icons users choose for a project.

- Design rules are in `docs/ICONS.md`. Add or change an icon with `.agents/skills/design-icon`.
- `icons.toml` and `picks/picks.toml` are the registries. `cargo xtask icons` generates `app/src/ui/icons.ts` and `docs/icons/index.html` from them.
- Only `black` and `none` are used as colors. `app/src/ui/Icon.tsx` applies the tint.
- `cargo xtask check-icons` checks format, margins, centering, pixel phase, registry and use. `cargo xtask icons sheet` renders a contact sheet.
