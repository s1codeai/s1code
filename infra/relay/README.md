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

Production uses `relay.s1code.dev`. Other stages use `relay-<stage>.s1code.dev`. All managed tunnel hostnames include the stage and a digest of the stage, account and environment. `S1CODE_RELAY_ZONE_OWNER_STAGE` selects the Alchemy stage that owns the shared zone and defaults to `prod`. `S1CODE_RELAY_HYPERDRIVE_ID` selects the stage's existing database binding. The deployment stack and account provisioning belong to M4a.2.
