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
- 1.25 stroke, round caps and joins, ink inside 1..15 (1..11 for a 12 grid micro master), and the ink box centred by visual mass within 0.25.
- Build from horizontal, vertical, and 45° lines with true arcs at the corners; take other angles from the object. No freeform curves.
- Put the outer ink edges of containers on whole pixels, so a centreline sits at edge ± 0.625. Every horizontal or vertical stroke must be centred on a coordinate ending in .125, .375, .625, or .875; otherwise both of its edges blur at 2x (`icon-phase`).
- Pick the keyline (wide 14×12, square 12×12, circle ⌀14, tall about 10×14). Let the long axis meet the keyline and keep the object's natural proportions. Icons that sit side by side share a keyline so their top and bottom edges line up.
- Outer corner radius by role: containers 2 (centreline 1.375), speech bubble 2.5, small sheets 1.5; concave corners stay sharp and nested corners stay concentric.
- Keep at least 1.5 clear between separate parts (at least the stroke where 1.5 cannot fit) and at least 1 across any enclosed counter. A badge is about 6 px at the bottom-right, with a clean cut of at least 1.5 around it.
- Outline first. The only solids are one group of identical dots (r 0.875 to 1.25) or identical squares (the `agent` pixel mark), a single solid shape that is the whole icon (`stop`, `favorited`), or the one filled panel region of a `<base>-on` state, all written `fill="black" stroke="none"`.
- Reuse the shared parts: plus 11 wide, close about 0.87 of the plus, 90° chevrons about 9×5, the `arrow-up` head on every arrow, git nodes as circles of centreline radius 1.375.
- Draw a micro master in `app/assets/icons/micro/` only for marks that trail text, with the same 1.25 stroke.
- Keep drafts outside `app/assets/icons/` until step 5, for example in your scratchpad.

## 3. Lint and look

```sh
cargo xtask icons sheet /abs/path/draft.svg <neighbour> <neighbour>
```

- The command prints format, safe-margin, centring, and phase problems for each file and the path of the PNG under `target/icons/`.
- Open the PNG. Check the enlarged master on the pixel grid and the real-size row on the light and dark app backgrounds.
- Put it next to two or three registered icons of the same family and compare weight, size, and corner roundness.
- When you build any other preview, render each icon the way NSH does: rasterize the whole SVG and tint it once (resvg, or a CSS `mask` with the SVG as a data URI). Never paint inline SVG with a translucent `currentColor`; every element then composites on its own and overlaps glow like a frame.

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

   `family` is one of `window`, `navigation`, `action`, `object`, `ai`, `status`. An on-state is named `<base>-on`, and its base icon must be registered too.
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
