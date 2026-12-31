# Mermaid runtime

`mermaid.tiny.txt` is an unchanged copy of `dist/mermaid.tiny.js` from [`@mermaid-js/tiny`](https://www.npmjs.com/package/@mermaid-js/tiny) `12.4.0` (MIT, see `LICENSE` and `THIRD_PARTY_NOTICES`). The app never runs it. `src/ui/RenderFrame.tsx` inlines the text into the sandboxed page, so diagrams never load from a CDN. The `.txt` name keeps it away from lint and type checks.

The tiny build saves 2.6 MB per diagram. It has no mind maps, architecture diagrams or KaTeX. Those fall back to a code block.

To update, run `npm pack @mermaid-js/tiny@<version>`, replace all three files and change the version above.
