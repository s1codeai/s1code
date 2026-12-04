---
name: design-icon
description: Add, redraw, or rename an s1code icon following the 16 grid design language, with lint, contact sheet, blind-read test, and owner approval. Use whenever a change needs an icon that does not exist yet or changes how an existing icon looks or what it means.
---

# Design an icon

Rules and the reasoning behind them live in `docs/ICONS.md`. The registry `app/assets/icons/icons.toml` is the single source of truth; `app/src/ui/icons.ts` and `docs/icons/index.html` are generated from it.

## 1. State the meaning, then search

- Write the meaning as one short phrase (it becomes the Chinese `meaning` in the registry).
- Search `app/assets/icons/icons.toml` for that meaning. If it exists, reuse that icon and stop here.
- One glyph has one meaning. Never reuse an existing glyph for a second meaning, and never draw a second glyph for an existing meaning.
- Name it by meaning in kebab-case (`workspace-add`, not `folder-plus`).

## 2. Draw on the grid

- Start from the exact root tag in `docs/ICONS.md`; children are only `path`, `rect`, `circle`.
- 1 stroke, round caps and joins, ink inside 1..15 (1..11 for a 12 grid micro master), and the ink box centred on the grid within 0.25.
- Pick the keyline (wide 14×12, square 12×12, circle ⌀13, tall 11×14) and put axis-aligned lines on whole or `.5` coordinates. Icons that sit side by side share a keyline so their top and bottom edges line up.
- Pure outline. The only solids are one group of identical dots (r 1 to 1.25) or identical squares (the `agent` pixel mark), or a single solid shape that is the whole icon, written `fill="black" stroke="none"`.
- Reuse the one soft head: chevrons 8 wide by 4 deep (6×3 on the 12 grid), arrowheads 4 back by 4.25 half-span (3×3.25), with Bézier tip controls at 0.26 of the arm. Gaps between parts are at least 1, ideally 1.5.
- Draw a micro master in `app/assets/icons/micro/` only for marks that trail text.
- Keep drafts outside `app/assets/icons/` until step 5, for example in your scratchpad.

## 3. Lint and look

```sh
cargo xtask icons sheet /abs/path/draft.svg <neighbour> <neighbour>
```

- The command prints format and safe-margin problems for each file and the path of the PNG under `target/icons/`.
- Open the PNG. Check the enlarged master on the pixel grid and the real-size row on the light and dark app backgrounds.
- Put it next to two or three registered icons of the same family and compare weight, size, and corner roundness.

## 4. Blind-read test

- Make a sheet that shows only the new icon under a neutral file name (copy it to `1.svg`).
- Start a fresh subagent with only the PNG path and ask what the icon depicts and what it would mean in a toolbar or menu. Do not tell it the intent.
- If the answer does not match the meaning, or names another s1code icon, redraw.

## 5. Owner approval

- Show the owner the sheet PNG and the blind-read answer.
- Do not register or wire the icon until the owner approves it explicitly.

## 6. Register and wire

1. Copy the SVG to `app/assets/icons/<name>.svg` (and `micro/<name>.svg` if any).
2. Add an entry to `app/assets/icons/icons.toml`:

   ```toml
   [[icon]]
   name = "workspace-add"
   meaning = "添加工作区"
   family = "action"
   micro = false
   ```

   `family` is one of `window`, `navigation`, `action`, `object`, `ai`, `status`.
3. Regenerate and wire the call site:

   ```sh
   cargo xtask icons
   ```

   `Icon size={12}` takes only names with a micro master; 14, 16, and 18 take any registered name.
4. Run the checks:

   ```sh
   cargo xtask check-icons
   cargo xtask lint
   ```

   `check-icons` also fails when a registered icon has no call site in `app/src`, so register an icon in the same change that uses it, and remove an icon from the registry and disk in the same change that drops its last use.
