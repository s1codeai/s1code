# Mermaid runtime

`mermaid.min.txt` is an unchanged copy of `dist/mermaid.min.js` from [`mermaid`](https://www.npmjs.com/package/mermaid) `12.4.0` (MIT, see `LICENSE` and `THIRD_PARTY_NOTICES`). The app never runs it. `src/ui/RenderFrame.tsx` inlines the text into the sandboxed page, so diagrams never load from a CDN. The `.txt` name keeps it away from lint and type checks.

This is the full build. The tiny one is 2.8 MB smaller and draws a diagram about 25 ms sooner, but it has no mind maps, architecture diagrams, formulas or ELK layout. The file is read when the first diagram comes near the visible part of a page, never at start.

The build contains libraries with their own licenses: KaTeX, Cytoscape and D3 (MIT and ISC), DOMPurify (Apache-2.0 or MPL-2.0) and [elkjs](https://github.com/kieler/elkjs) (EPL-2.0, source in its repository).

To update, run `npm pack mermaid@<version>`, replace all three files and change the version above.
