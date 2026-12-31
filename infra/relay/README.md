# S1 Connect relay

The relay links signed-in accounts to machines, manages their Cloudflare tunnels and passes on signed health and credential requests. The contracts with client and daemon are in `vendor/contracts/`. Where the code comes from is in [LICENSE](./LICENSE).

## Check

From this directory, with Node.js 26:

```sh
npm ci --ignore-scripts
npm run typecheck
npm test
```

The tests use in-process HTTP handlers, fake Cloudflare and Clerk replies, and PGlite. `fixtures/connect-v1.json` holds recorded envelopes from a loopback deployment with throwaway keys.

## Stages

| Stage | Address | Used by |
| :--- | :--- | :--- |
| `prod` | `relay.s1code.dev` | Stable and nightly builds |
| `dev-owner` | `relay-dev-owner.s1code.dev` | Debug builds and the Web client |

- A build has its relay, Clerk instance and client ID built in (`crates/s1-protocol/src/connect.rs`).
- `prod` owns the DNS zone and the other stages refer to it, so deploy `prod` first.
- Deploy `dev-owner` before you test S1 Connect from a debug build and destroy it afterwards. That keeps the zone and the database but not the signing key, so machines have to link again.
- The names of managed tunnels contain the stage and a digest of stage, account and machine.

## Behavior to keep

- The Worker runs near the database, because one link takes dozens of queries.
- Creating a tunnel gets 30 seconds here and 35 in the client, so the relay always answers first.
- An approved host request is spent when the link is made. If that fails, the approval goes back and the host tries again.
- The device flow uses a public OAuth client. The Worker checks its ID before it accepts a token. The interactive flow has its own Clerk audience.

## Deploy

`alchemy.run.ts` declares the stack and keeps its state in the account's Alchemy store. A stage needs a PostgreSQL database behind the Hyperdrive configuration in `S1CODE_RELAY_HYPERDRIVE_ID`.

```sh
npm run migrate
npm run deploy -- --stage <stage> --yes --no-input
```

- `.github/workflows/deploy-relay.yml` runs both and lists every variable they need. The values are in the GitHub Environment `relay-<stage>`. With `action: destroy` it removes a stage.
- `migrate` connects as a role that owns the schema (`RELAY_DATABASE_MIGRATION_URL`).
- The first deploy in an account needs `npx alchemy state bootstrap --backend cloudflare`.
- The consent screen links to the pages in `infra/site`. Keep the privacy page in step with what the relay stores.

## Cleanup

One trigger per hour removes expired proofs and requests, finishes account deletions and lists tunnels. Running it more often would keep the database awake. Requests check their own deadlines, so nothing depends on the sweep.

- `prod` only reports tunnels. No setting lets the schedule disconnect, change or delete one there. `npm run tunnels:census -- prod` makes the same list by hand.
- Other stages take `off`, `dry-run` or `enabled` in `S1CODE_RELAY_TUNNEL_CLEANUP_MODE` and `S1CODE_RELAY_LEGACY_TUNNEL_CLEANUP_MODE`.
- A tunnel qualifies after two hours down, one hour without ever connecting, or two days if the host cannot recover it.
- Before it deletes one, the consumer checks policy, owner, generation, status and age again. Authorization and DNS record stay, for recovery.
- Failures that repeat go to the dead-letter queue. Look at the message and the current owner before you send it again.
