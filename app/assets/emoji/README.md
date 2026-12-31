# Emoji shortcodes

`shortcodes.json` maps the names GitHub accepts between colons to emoji. It is `nameToEmoji` from [`gemoji`](https://www.npmjs.com/package/gemoji) `8.1.0` (MIT, see `LICENSE`), sorted by name. `src/ui/markdownSource.ts` reads it.

To update, run `npm pack gemoji@<version>`, write `nameToEmoji` as JSON and change the version above.
