# s1code.dev

The home page, the S1 Connect pages for signing in, for consent and for a device code, and the privacy page. `build.ts` renders each page to one HTML file with its styles, script and artwork inside, so a page needs a single request. `worker.ts` answers `/`, `/sign-in`, `/oauth-consent` and `/device` in the visitor's language.

```sh
npm ci --ignore-scripts
npm run build
npm run typecheck
npm test
npm run deploy
```

`npm test` needs Google Chrome. It serves the pages with their real headers, uses a stand-in for Clerk, and fails when a page exceeds its transfer budget or loads anything it should not.

## Performance rules

- Nothing outside the page is loaded, except Clerk's script on the S1 Connect pages. There are no web fonts.
- The artwork is drawn in the HTML. Scripts only move it.
- Motion runs only while it is on screen, and one lane at a time. Off screen the page does no work.

## Clerk

These are custom pages on top of Clerk's browser library, following its [custom consent page](https://clerk.com/docs/guides/configure/auth-strategies/oauth/custom-consent-page) requirements. The production instance needs these settings:

- Paths: sign-in, sign-up and signing out at `https://s1code.dev/sign-in`, OAuth consent at `https://s1code.dev/oauth-consent`, device verification at `https://s1code.dev/device`. Deploy the pages before changing the paths.
- Password off, email code on.

Clerk can ask for a security check at any step, most often for a new account. The sign-in page runs that check and shows its box when a person has to tick it. An automated browser always has to, so trying out a new account needs a person.

Nobody is sent to Clerk's Account Portal for this: its pages list Clerk's icon before ours, and signing out there ends on Clerk's sign-in page whatever the paths say. Someone who opens the sign-in page without a request from an app sees the account on that page. Only the deletion of an account is still on the portal.

Set `S1CODE_SITE_CLERK` to another Clerk Frontend API address to build against that instance.

## Return page

The app and the daemon answer the sign-in callback themselves with `crates/s1-client-core/src/net/remote/returned.html`. It is generated from `src/pages/returned.ts` by `npm run return-page`, and a test fails when the two differ.
