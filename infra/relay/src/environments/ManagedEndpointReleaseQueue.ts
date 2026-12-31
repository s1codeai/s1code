import type * as Cloudflare from "@alchemy.run/cloudflare";
import * as Context from "effect/Context";
import * as Effect from "effect/Effect";
import * as Option from "effect/Option";
import * as Schema from "effect/Schema";
import * as Stream from "effect/Stream";

import * as RelayConfiguration from "../Config.ts";
import * as ManagedEndpointProvider from "./ManagedEndpointProvider.ts";

export const ReleaseJob = Schema.Struct({
  userId: Schema.String,
  environmentId: Schema.String,
  tunnelId: Schema.String,
  status: Schema.Literals(["down", "inactive"]),
  inactiveBefore: Schema.String,
  legacy: Schema.Boolean,
});
export type ReleaseJob = typeof ReleaseJob.Type;

export class ManagedEndpointReleaseQueueSender extends Context.Service<
  ManagedEndpointReleaseQueueSender,
  {
    readonly sendBatch: (
      jobs: ReadonlyArray<ReleaseJob>,
    ) => Effect.Effect<void, Cloudflare.Queues.SendError>;
  }
>()("s1code-relay/environments/ManagedEndpointReleaseQueue/ManagedEndpointReleaseQueueSender") {}

const RELEASE_CONCURRENCY = 4;
const RATE_LIMITED_RETRY_DELAY_SECONDS = 120;

const decodeJob = Schema.decodeUnknownOption(ReleaseJob);

export const processBatch = Effect.fn("relay.managed_endpoint_reaper.release_batch")(function* (
  stream: Stream.Stream<Cloudflare.Queues.Message<unknown>>,
) {
  const provider = yield* ManagedEndpointProvider.ManagedEndpointProvider;
  const config = yield* RelayConfiguration.RelayConfiguration;
  const messages = yield* Stream.runCollect(stream);
  let deleted = 0;
  let deletedLegacy = 0;
  let skipped = 0;
  let disabled = 0;
  let failed = 0;
  let rateLimited = false;

  yield* Effect.forEach(
    messages,
    Effect.fnUntraced(function* (message) {
      const job = decodeJob(message.body);
      if (Option.isNone(job)) {
        message.retry();
        yield* Effect.logWarning("Tunnel release message is not a release job; retrying message", {
          messageId: message.id,
        });
        return;
      }
      const { userId, environmentId, tunnelId, status, inactiveBefore, legacy } = job.value;
      const mode = legacy
        ? config.legacyManagedEndpointCleanupMode
        : config.managedEndpointCleanupMode;
      if (mode !== "enabled") {
        message.ack();
        disabled += 1;
        return;
      }
      if (rateLimited) {
        message.retry({ delaySeconds: RATE_LIMITED_RETRY_DELAY_SECONDS });
        return;
      }
      const result = yield* provider
        .releaseWithOutcome({
          userId,
          environmentId,
          expectedTunnelId: tunnelId,
          expectedInactiveBefore: inactiveBefore,
          expectedStatus: status,
          ...(legacy ? { markReleased: true } : {}),
        })
        .pipe(Effect.result);
      if (result._tag === "Failure") {
        failed += 1;
        const limited = ManagedEndpointProvider.isCloudflareRateLimited(result.failure);
        if (limited) rateLimited = true;
        message.retry(limited ? { delaySeconds: RATE_LIMITED_RETRY_DELAY_SECONDS } : undefined);
        yield* Effect.logWarning("Failed to delete an inactive managed tunnel", {
          tunnelId,
          legacy,
          cause: result.failure,
        });
        return;
      }
      message.ack();
      if (result.success !== "deleted") {
        skipped += 1;
        return;
      }
      deleted += 1;
      if (legacy) deletedLegacy += 1;
      yield* Effect.logInfo("Deleted an inactive managed tunnel", { tunnelId, status, legacy });
    }),
    { concurrency: RELEASE_CONCURRENCY, discard: true },
  );

  const result = {
    received: messages.length,
    deleted,
    deletedLegacy,
    skipped,
    disabled,
    failed,
    rateLimited,
  };
  yield* Effect.annotateCurrentSpan(
    Object.fromEntries(
      Object.entries(result).map(([key, value]) => [`relay.managed_endpoint_reaper.${key}`, value]),
    ),
  );
  return result;
});
