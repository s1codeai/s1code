import * as NodeRuntime from "@effect/platform-node/NodeRuntime";
import * as PgClient from "@effect/sql-pg/PgClient";
import { makeWithDefaults } from "drizzle-orm/effect-postgres";
import { migrate } from "drizzle-orm/effect-postgres/migrator";
import * as Config from "effect/Config";
import * as Console from "effect/Console";
import * as Effect from "effect/Effect";

const migrationsFolder = new URL("../migrations/postgres/", import.meta.url).pathname;

const program = Effect.gen(function* () {
  const client = yield* PgClient.PgClient;
  const db = yield* makeWithDefaults();
  yield* migrate(db, { migrationsFolder, migrationsTable: "relay_migrations" });
  const rows = yield* client<{ count: string }>`SELECT count(*)::text AS count FROM drizzle.relay_migrations`;
  yield* Console.log(`Relay database is at ${rows[0]?.count ?? "0"} applied migrations`);
});

program.pipe(
  Effect.provide(PgClient.layerConfig({ url: Config.Redacted("RELAY_DATABASE_MIGRATION_URL") })),
  NodeRuntime.runMain,
);
