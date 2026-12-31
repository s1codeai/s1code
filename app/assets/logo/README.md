# Logo

Black and white. An `S` and a `1` form one square block of round-ended strokes of equal width. Made for this project, under the repository's license.

| File | Use |
| --- | --- |
| `mark.svg`, `mark-inverse.svg` | Black on light, white on dark |
| `mark-inline.svg` | `mark.svg` cropped to its edges, for use beside text |
| `mark-animated.svg` | The `1` drops in. Follows `currentColor` and respects reduced motion |
| `mark-s.svg`, `mark-one.svg` | The two halves of `mark-inline.svg`, used by the welcome page |
| `app-icon.svg`, `app-icon-light.svg` | App icons |
| `app-icon-macos.svg`, `app-icon-macos.png` | The app icon on the macOS grid. The PNG is `icon` in `nsh.json` |
| `lockup.svg` | An early wordmark, kept for reference |

## Construction

The view box is 512 × 512 and the shape fills the middle 314 × 314.

- Strokes are 66 wide with round ends of radius 33. The bends of the `S` have an outer radius of 95 and an inner radius of 29.
- The top bar of the `S` is short, and the flag of the `1` fills that corner. The gap between both letters is 28 everywhere.

## Wordmark

`LogoMark` in `app/src/ui/AppMark.tsx` sets `mark-inline.svg` at 11 px beside `Code` in the interface font (13 px, semibold). The mark stands half a point below the baseline, 2 px before the `C`. The website keeps these proportions. A narrow sidebar shows only the 16 px mark.

## Use

- Pure black or white. No gradients, shadows or outlines.
- Clear space of at least one stroke width. Never below 16 px.
- Do not stretch or rotate it, and do not change the gap between the letters.
- Render `app-icon-macos.png` from its SVG with headless Chrome at 1024 × 1024 on a transparent background.
