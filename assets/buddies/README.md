# s1code plush buddies

This standalone collection preserves the soft-shadow design with asymmetric white eyes. It has no dependency on the s1code client or daemon.

![Eight plush buddies with the default soft coat](contact.png)

Open [studio.html](studio.html) offline to compare shadows, try the motion, or switch coats. Each folder contains the same eight transparent 1024 × 1024 PNGs.

- [Short](png/short)
- [Soft](png/soft) (default)
- [Fluffy](png/fluffy)

For the interactive version, keep [FuzzyBuddy.tsx](src/FuzzyBuddy.tsx), [fiber.ts](src/fiber.ts), and [eyes.css](src/eyes.css) together in a React project. See [NOTICE.txt](NOTICE.txt) for credits and license notices.

## Rebuild and verify

Run these commands from this directory with Node.js and npm installed.

```sh
npm ci
npx playwright install chromium
npm run check
npm run build
npm test
```

Use `npm test -- --export` to also replace the PNGs and contact sheet with fresh Chromium renders.
