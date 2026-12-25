import { describe, expect, it } from "@effect/vitest";
import * as NodeServices from "@effect/platform-node/NodeServices";
import { PGlite } from "@electric-sql/pglite";
import * as Duration from "effect/Duration";
import * as Effect from "effect/Effect";
import * as Layer from "effect/Layer";
import * as Path from "effect/Path";
import * as TestClock from "effect/testing/TestClock";
import { eq, type SQL } from "drizzle-orm";
import { PgDialect } from "drizzle-orm/pg-core";
import { drizzle } from "drizzle-orm/pglite";
import { migrate } from "drizzle-orm/pglite/migrator";

import * as RelayDb from "../db.ts";
import { relayEnvironmentLinks } from "../persistence/schema.ts";
import * as EnvironmentLinks from "./EnvironmentLinks.ts";

describe("EnvironmentLinks", () => {
  it.effect("revokes only the active link owned by the requesting user", () => {
    const updateValues: Array<Record<string, unknown>> = [];
    const whereConditions: Array<unknown> = [];
    const fakeDb = {
      update: (table: unknown) => {
        expect(table).toBe(relayEnvironmentLinks);
        return {
          set: (values: Record<string, unknown>) => {
            updateValues.push(values);
            return {
              where: (condition: unknown) => {
                whereConditions.push(condition);
                return {
                  returning: () => {
                    return Effect.succeed([{ environmentId: "env-1" }]);
                  },
                };
              },
            };
          },
        };
      },
    } as unknown as RelayDb.RelayDb["Service"];

    return Effect.gen(function* () {
      const links = yield* EnvironmentLinks.EnvironmentLinks;
      const revoked = yield* links.revokeForUser({
        userId: "user-1",
        environmentId: "env-1",
      });

      expect(revoked).toBe(true);
      expect(updateValues).toHaveLength(1);
      expect(updateValues[0]?.revokedAt).toEqual(updateValues[0]?.updatedAt);
      expect(typeof updateValues[0]?.revokedAt).toBe("string");
      expect(whereConditions).toHaveLength(1);

      const dialect = new PgDialect();
      const query = dialect.sqlToQuery(whereConditions[0] as never);
      expect(query.sql).toContain('"relay_environment_links"."user_id" = $1');
      expect(query.sql).toContain('"relay_environment_links"."environment_id" = $2');
      expect(query.sql).toContain('"relay_environment_links"."revoked_at" is null');
      expect(query.params).toEqual(["user-1", "env-1"]);
    }).pipe(
      Effect.provide(
        EnvironmentLinks.layer.pipe(Layer.provide(Layer.succeed(RelayDb.RelayDb, fakeDb))),
      ),
    );
  });

  it.effect("dates a machine from when it was added again, not from its first link", () =>
    Effect.gen(function* () {
      const path = yield* Path.Path;
      const migrationsFolder = yield* path.fromFileUrl(new URL("../../migrations/postgres/", import.meta.url));
      const pg = yield* Effect.acquireRelease(
        Effect.sync(() => new PGlite()),
        (client) => Effect.promise(() => client.close()),
      );
      const real = drizzle({ client: pg });
      yield* Effect.promise(() => migrate(real, { migrationsFolder, migrationsTable: "relay_migrations" }));
      const db = {
        $client: { withTransaction: <A, E, R>(effect: Effect.Effect<A, E, R>) => effect },
        execute: (query: SQL) => Effect.promise(() => real.execute(query)),
        insert: (table: typeof relayEnvironmentLinks) => ({
          values: (row: typeof relayEnvironmentLinks.$inferInsert) => ({
            onConflictDoUpdate: (config: never) =>
              Effect.promise(() => real.insert(table).values(row).onConflictDoUpdate(config)),
          }),
        }),
        update: (table: typeof relayEnvironmentLinks) => ({
          set: (values: Partial<typeof relayEnvironmentLinks.$inferInsert>) => ({
            where: (condition: SQL) => Effect.promise(() => real.update(table).set(values).where(condition)),
          }),
        }),
      } as unknown as RelayDb.RelayDb["Service"];
      const environmentId = "00000000-0000-4000-a000-000000000001";
      const link = Effect.gen(function* () {
        const links = yield* EnvironmentLinks.EnvironmentLinks;
        yield* links.upsert({
          userId: "user-1",
          request: { managedTunnelsEnabled: true },
          proof: { environmentId, environmentPublicKey: "key", descriptor: { label: "Server" } },
          endpoint: { httpBaseUrl: "https://one.invalid", wsBaseUrl: "wss://one.invalid", providerKind: "cloudflare_tunnel" },
        } as unknown as Parameters<(typeof links)["upsert"]>[0]);
        const [row] = yield* Effect.promise(() => real.select().from(relayEnvironmentLinks));
        return row?.createdAt;
      }).pipe(
        Effect.provide(EnvironmentLinks.layer.pipe(Layer.provide(Layer.succeed(RelayDb.RelayDb, db)))),
      );

      const added = yield* link;
      yield* TestClock.adjust(Duration.minutes(5));
      expect(yield* link).toBe(added);

      yield* Effect.promise(() =>
        real.update(relayEnvironmentLinks).set({ revokedAt: "1970-01-01T00:06:00.000Z" }).where(eq(relayEnvironmentLinks.environmentId, environmentId)),
      );
      yield* TestClock.adjust(Duration.minutes(5));
      expect(yield* link).toBe("1970-01-01T00:10:00.000Z");
    }).pipe(Effect.scoped, Effect.provide(NodeServices.layer)),
  );
});
