# S1 Connect relay

The relay links signed-in accounts to environments, manages Cloudflare tunnels and brokers signed health and credential requests. The client and daemon contracts live in `vendor/contracts/`. The upstream revision and imported source paths are recorded in `LICENSE`.

## Local verification

Run these commands from `infra/relay/` with Node.js 26 and npm.

```sh
npm ci --ignore-scripts
npm run typecheck
npm test
```

The suite uses in-process HTTP handlers, fake Cloudflare and Clerk responses, and PGlite. Alchemy tests use an in-memory state store and write client configuration to a temporary directory.

## Database and stages

The initial migration targets an empty PostgreSQL database. Its single `DO` block lets Drizzle apply the complete baseline through a prepared query. The PGlite test runs the migrator twice against the same database and exercises the resulting allocation rules.

Production uses `relay.s1code.dev`. Other stages use `relay-<stage>.s1code.dev`. All managed tunnel hostnames include the stage and a digest of the stage, account and environment. The `prod` stage adopts and retains the shared zone; every other stage references it, so deploy `prod` first. `S1CODE_RELAY_HYPERDRIVE_ID` selects the stage's existing database binding.

The `prod` stage serves stable and nightly builds with the Clerk production instance and the Neon `prod` branch. Release builds embed the `prod` relay, Clerk instance and client ID, and debug builds and the Web client embed `dev-owner` (`crates/s1-protocol/src/connect.rs`). `dev-owner` uses the Clerk development instance and the Neon `dev-owner` branch, and runs only while someone develops against it: deploy it before testing S1 Connect from a debug build, and destroy it afterwards (the `Deploy S1 Connect relay` workflow with `action: destroy`, or `npm run destroy -- --stage dev-owner`). Destroying a stage keeps the zone and the database but not its signing key, so machines linked to it link again after the next deploy.

The Worker asks Cloudflare to place it near the database (`aws:ap-southeast-1`), because one link takes dozens of queries and a Worker started in another region spends seconds on each round trip. Creating a tunnel gets 30 seconds on the relay and 35 seconds on the client, so the relay always answers first.

An approved host request is spent when the link is made. If creating the link fails or the request is interrupted, the approval goes back and the host tries again on its own. Linking a machine again renews the date it was added.

The public Clerk OAuth application for the device flow is configured with `S1CODE_CLERK_CLIENT_ID` on the Worker and client. The Worker checks the authenticated OAuth client ID before accepting an access-token subject. The interactive JWT flow uses the relay-specific Clerk audience. The recorded daemon and relay envelopes in `fixtures/connect-v1.json` use an isolated loopback deployment and disposable signing keys.

## Deploy

`alchemy.run.ts` declares the stack. Its state lives in the account's Alchemy state store on Cloudflare. A stage needs an existing PostgreSQL database reachable through the Hyperdrive configuration in `S1CODE_RELAY_HYPERDRIVE_ID`. Migrations run separately with a role that owns the schema.

```sh
npm run migrate
npm run deploy -- --stage <stage> --yes --no-input
```

`migrate` reads `RELAY_DATABASE_MIGRATION_URL`. `deploy` reads `CLOUDFLARE_ACCOUNT_ID`, `CLOUDFLARE_API_TOKEN`, `CLERK_SECRET_KEY`, `CLERK_PUBLISHABLE_KEY`, `CLERK_JWT_AUDIENCE`, `S1CODE_CLERK_CLIENT_ID`, `S1CODE_RELAY_HYPERDRIVE_ID`, `S1CODE_RELAY_CLIENT_CONFIG_ENV` and, when set, `CLERK_WEBHOOK_SIGNING_SECRET`. The first deploy in an account needs `npx alchemy state bootstrap --backend cloudflare`. The `Deploy S1 Connect relay` workflow runs both steps with the stage's `relay-<stage>` GitHub Environment.

The production Google OAuth consent screen links to the home and privacy pages on `s1code.dev`, so keep them in step with what the relay stores. They live in `infra/site/` and deploy with `npx wrangler deploy` from that directory, using the same Cloudflare account and token.

## Maintenance and tunnel ownership

A single trigger at the top of each UTC hour prunes expired replay proofs and host requests, processes pending account deletions and inventories tunnels. The Cloudflare rate-limit guard also reads Postgres, so a separate minute-by-minute inventory would keep waking Neon. Authorization, approval codes and replay checks enforce their own deadlines on every request. Cleanup only removes stored records. A host request has a separate retention period after expiry. Account deletion work can wait until the next sweep after its settlement period.

Production forces both tunnel classes to `dry-run`, regardless of environment overrides. It creates no release queue. Scheduled inventory cannot disconnect a connector, remove DNS or delete a tunnel. Explicit unlinking and account deletion retain their own authorization and cleanup paths. The deploy workflow prints only aggregate tunnel counts and checks the installed schedule and public health endpoint. To run the same inventory independently, use `npm run tunnels:census -- prod` with the Cloudflare credentials above.

Nonproduction stages default to `off`. The stage variables `S1CODE_RELAY_TUNNEL_CLEANUP_MODE` and `S1CODE_RELAY_LEGACY_TUNNEL_CLEANUP_MODE` support `off`, `dry-run` and `enabled`. Recoverable tunnels qualify after two hours down or one hour without ever connecting. Hosts without recovery have a separate two-day grace period. A sweep skips unmatched allocations, replacement tunnels and missing timestamps. When enabled, a queue consumer rechecks the policy, ownership, generation, status and inactivity cutoff before deletion. It keeps the host authorization and DNS record for recovery. Rate limits defer further work. Repeated failures go to the dead-letter queue. Inspect those messages and current ownership before redelivery.
