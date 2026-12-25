import * as Arr from "effect/Array";
import * as Alchemy from "alchemy";
import * as Cloudflare from "@alchemy.run/cloudflare";
import * as Drizzle from "@alchemy.run/drizzle/Postgres";
import * as Config from "effect/Config";
import * as Cause from "effect/Cause";
import * as Digest from "effect/crypto/Digest";
import * as Mac from "effect/crypto/Mac";
import * as SecureRandom from "effect/crypto/SecureRandom";
import * as Signature from "effect/crypto/Signature";
import * as Effect from "effect/Effect";
import * as Layer from "effect/Layer";
import * as Option from "effect/Option";
import * as Redacted from "effect/Redacted";
import * as Etag from "effect/http/Etag";
import * as HttpMiddleware from "effect/http/HttpMiddleware";
import * as HttpPlatform from "effect/http/HttpPlatform";
import * as HttpRouter from "effect/http/HttpRouter";
import * as HttpApiBuilder from "effect/http-api/HttpApiBuilder";
import * as HttpApiScalar from "effect/http-api/HttpApiScalar";

import { RelayApi } from "../vendor/contracts/relay.ts";

import {
  RELAY_HTTP_ROUTER_CONFIG,
  traceRelayHttpRequestWith,
  withoutCapturedParentSpan,
} from "./http/Api.ts";
import * as CloudMintSigner from "./auth/CloudMintSigner.ts";
import * as RelayHttpApi from "./http/Api.ts";
import { ManagedEndpointZone, RelayApiZone, RelayDeploymentConfig } from "./zone.ts";
import {
  MAINTENANCE_CRON,
  maintenancePolicy,
  PRODUCTION_STAGE,
  RELAY_WORKER_OBSERVABILITY,
  RELAY_WORKER_PLACEMENT,
  relayResourceNameForStage,
} from "./deploymentConfig.ts";
import * as Observability from "./observability.ts";
import * as DpopProofs from "./auth/DpopProofs.ts";
import * as RelayTokens from "./auth/RelayTokens.ts";
import * as EnvironmentCredentials from "./environments/EnvironmentCredentials.ts";
import * as EnvironmentLinks from "./environments/EnvironmentLinks.ts";
import * as ManagedEndpointAllocations from "./environments/ManagedEndpointAllocations.ts";
import * as RelayDb from "./db.ts";
import * as RelayConfiguration from "./Config.ts";
import * as CloudflareApiPause from "./environments/CloudflareApiPause.ts";
import * as EnvironmentConnector from "./environments/EnvironmentConnector.ts";
import * as HostRequests from "./environments/HostRequests.ts";
import * as EnvironmentLinker from "./environments/EnvironmentLinker.ts";
import * as ManagedEndpointProvider from "./environments/ManagedEndpointProvider.ts";
import * as ManagedEndpointReleaseQueue from "./environments/ManagedEndpointReleaseQueue.ts";
import * as ManagedEndpointReaper from "./environments/ManagedEndpointReaper.ts";
import * as ManagedTunnelLimits from "./environments/ManagedTunnelLimits.ts";
import * as ManagedTunnelBinding from "./environments/ManagedTunnelBinding.ts";
import * as AccountDeletion from "./accounts/AccountDeletion.ts";
import * as AccountEmails from "./accounts/AccountEmails.ts";

const layerWebcrypto = Layer.mergeAll(
  Digest.layerWebCrypto,
  Mac.layerWebCrypto,
  Signature.layerWebCrypto,
).pipe(Layer.provideMerge(SecureRandom.layerWebCrypto));

const layerHttpPlatformNotSupported = Layer.succeed(HttpPlatform.HttpPlatform, {
  platform: "web",
  compression: {
    algorithms: new Set<HttpPlatform.CompressionAlgorithm>(),
    compressResponse: (response) => Effect.succeed(response),
  },
  fileResponse: Effect.fn("HttpPlatform.fileResponse")(function () {
    return Effect.die("Relay API does not serve filesystem responses");
  }),
  fileWebResponse: Effect.fn("HttpPlatform.fileWebResponse")(function () {
    return Effect.die("Relay API does not serve file responses");
  }),
});

const layerRelayApi = Layer.mergeAll(
  RelayHttpApi.layerHealthApi,
  RelayHttpApi.layerMetadataApi,
  RelayHttpApi.layerClientApi,
  RelayHttpApi.layerTokenApi,
  RelayHttpApi.layerDpopClientApi,
  RelayHttpApi.layerServerApi,
  RelayHttpApi.layerHostEnrollmentApi,
);

const RelayTunnelReleaseQueue = Cloudflare.Queues.Queue("RelayTunnelReleaseQueue");
const RelayTunnelReleaseDeadLetterQueue = Cloudflare.Queues.Queue("RelayTunnelReleaseDeadLetterQueue");
const CloudMintKeyPair = Alchemy.KeyPair("CloudMintKeyPair");

export class Api extends Cloudflare.Worker<Api, {}>()("Api") {}

export const layer = Api.make(
  RelayDeploymentConfig.pipe(
    Effect.map(({ relayPublicDomain, stage }) => ({
      name: relayResourceNameForStage("s1code-relay", stage),
      main: import.meta.filename,
      compatibility: {
        date: "2026-05-22",
        flags: ["nodejs_compat"],
      },
      domain: relayPublicDomain,
      observability: RELAY_WORKER_OBSERVABILITY,
      placement: RELAY_WORKER_PLACEMENT,
    })),
    Effect.orDie,
  ),
  Effect.gen(function* () {
    const { relayPublicOrigin, stage, relayApiZoneName } = yield* RelayDeploymentConfig;
    const cloudMintKeyPair = yield* CloudMintKeyPair;
    const relayApiZone = yield* RelayApiZone;
    const managedEndpointZone = yield* ManagedEndpointZone;
    const clerkSecretKey = yield* Config.Redacted("CLERK_SECRET_KEY");
    const clerkPublishableKey = yield* Config.String("CLERK_PUBLISHABLE_KEY");
    const clerkJwtAudience = yield* Config.String("CLERK_JWT_AUDIENCE");
    const clerkOAuthClientId = Option.getOrUndefined(yield* Config.option(Config.NonEmptyString("S1CODE_CLERK_CLIENT_ID")));
    const clerkWebhookSigningSecret = Option.getOrUndefined(
      Option.filter(
        yield* Config.option(Config.Redacted("CLERK_WEBHOOK_SIGNING_SECRET")),
        (value) => Redacted.value(value).trim().length > 0,
      ),
    );
    const cloudMintPrivateKey = yield* cloudMintKeyPair.privateKey;
    const cloudMintPublicKey = yield* cloudMintKeyPair.publicKey;
    const hyperdrive = yield* Cloudflare.Hyperdrive.Connect(
      Cloudflare.Hyperdrive.lookup("RelayHyperdrive", {
        hyperdriveId: yield* Config.NonEmptyString("S1CODE_RELAY_HYPERDRIVE_ID"),
      }),
    );
    const db = yield* Drizzle.Postgres(hyperdrive.connectionString, {
      client: { prepare: false },
    });

    const managedEndpointTunnelBinding = yield* ManagedTunnelBinding.ManagedTunnel();
    yield* yield* relayApiZone.zoneId;
    const managedEndpointDnsBinding = yield* Cloudflare.DNS.ReadWriteDns(managedEndpointZone);
    const managedEndpointZoneName = yield* managedEndpointZone.name;
    const { managedEndpointCleanupMode, legacyManagedEndpointCleanupMode, canRelease } =
      maintenancePolicy(
        stage,
        yield* RelayConfiguration.managedEndpointCleanupModeConfig,
        yield* RelayConfiguration.legacyManagedEndpointCleanupModeConfig,
      );
    const tunnelReleaseQueue = canRelease ? yield* RelayTunnelReleaseQueue : undefined;
    const tunnelReleaseQueueSender = tunnelReleaseQueue === undefined
      ? undefined
      : yield* Cloudflare.Queues.WriteQueue(tunnelReleaseQueue);
    const legacyTunnelGraceMinutes = Option.getOrUndefined(
      yield* RelayConfiguration.legacyTunnelGraceMinutesConfig,
    );
    const alchemyRuntimeContext: Alchemy.BaseRuntimeContext = yield* Cloudflare.Worker;

    const hostRequestCreateRateLimit = yield* Cloudflare.RateLimit(
      "HOST_REQUEST_CREATE_RATE_LIMIT",
      {
        namespaceId: 1004,
        simple: {
          limit: HostRequests.HOST_REQUEST_CREATE_RATE_LIMIT.limit,
          period: HostRequests.HOST_REQUEST_CREATE_RATE_LIMIT.periodSeconds,
        },
      },
    );
    const layerHostRequestRateLimiter = Layer.succeed(HostRequests.HostRequestRateLimiter, {
      allowCreate: (key) =>
        hostRequestCreateRateLimit.limit({ key }).pipe(
          Effect.map((result) => result.success),
          Effect.provideService(Alchemy.RuntimeContext, alchemyRuntimeContext),
          Effect.catch((error) =>
            Effect.logWarning("Rate limiter unavailable", { error: error.message }).pipe(
              Effect.andThen(
                Effect.annotateCurrentSpan({ "relay.host_requests.rate_limiter_failed_open": true }),
              ),
              Effect.as(true),
            ),
          ),
        ),
    });

    const accountEmailSender = AccountEmails.accountEmailSender(relayApiZoneName);
    if (stage === PRODUCTION_STAGE) {
      yield* Cloudflare.Email.SendingSubdomain("AccountEmailDomain", {
        zoneId: relayApiZone.zoneId,
        name: accountEmailSender.domain,
        previewEnabled: false,
      });
    }
    const accountEmail = yield* Cloudflare.Email.Send(
      yield* Cloudflare.Email.SendEmail("ACCOUNT_EMAIL", {
        allowedSenderAddresses: [accountEmailSender.address],
      }),
    );

    const loadSettings = Effect.gen(function* () {
      return RelayConfiguration.RelayConfiguration.of({
        relayIssuer: relayPublicOrigin,
        clerkSecretKey,
        clerkPublishableKey,
        clerkJwtAudience,
        ...(clerkOAuthClientId ? { clerkOAuthClientId } : {}),
        ...(clerkWebhookSigningSecret ? { clerkWebhookSigningSecret } : {}),
        cloudMintPrivateKey: yield* cloudMintPrivateKey,
        cloudMintPublicKey: yield* cloudMintPublicKey,
        managedEndpointBaseDomain: yield* managedEndpointZoneName,
        managedEndpointNamespace: stage,
        managedEndpointCleanupMode,
        legacyManagedEndpointCleanupMode,
        ...(legacyTunnelGraceMinutes === undefined ? {} : { legacyTunnelGraceMinutes }),
      });
    });

    const layerTunnelReleaseQueueSender = Layer.succeed(
      ManagedEndpointReleaseQueue.ManagedEndpointReleaseQueueSender,
      ManagedEndpointReleaseQueue.ManagedEndpointReleaseQueueSender.of({
        sendBatch: Effect.fn("ManagedEndpointReleaseQueueSender.sendBatch")(
          function* (jobs) {
            if (tunnelReleaseQueueSender === undefined) {
              return yield* Effect.die("Tunnel release is disabled");
            }
            yield* Effect.forEach(
              Arr.chunksOf(jobs, 100),
              (chunk) => tunnelReleaseQueueSender.sendBatch(chunk.map((body) => ({ body }))),
              { discard: true },
            );
          },
          Effect.provideService(Alchemy.RuntimeContext, alchemyRuntimeContext),
        ),
      }),
    );

    const layerRuntime = Layer.empty.pipe(
      Layer.provideMerge(EnvironmentConnector.layer),
      Layer.provideMerge(
        HostRequests.layer.pipe(
          Layer.provideMerge(EnvironmentLinker.layer),
          Layer.provideMerge(
            Layer.mergeAll(HostRequests.layerStore, HostRequests.layerClerkAccountAddresses),
          ),
        ),
      ),
      Layer.provideMerge(
        Layer.mergeAll(
          ManagedEndpointReaper.layer.pipe(Layer.provide(layerTunnelReleaseQueueSender)),
          AccountDeletion.layer.pipe(
            Layer.provide(
              AccountEmails.layer({
                from: accountEmailSender.address,
                send: (message) =>
                  accountEmail
                    .send(message)
                    .pipe(Effect.provideService(Alchemy.RuntimeContext, alchemyRuntimeContext)),
              }),
            ),
          ),
        ),
      ),
      Layer.provideMerge(
        ManagedEndpointProvider.layerCloudflareBindings(
          managedEndpointTunnelBinding,
          managedEndpointDnsBinding,
          alchemyRuntimeContext,
        ),
      ),
      Layer.provideMerge(DpopProofs.layer),
      Layer.provideMerge(EnvironmentCredentials.layer),
      Layer.provideMerge(
        Layer.mergeAll(
          CloudflareApiPause.layer,
          EnvironmentLinks.layer,
          ManagedEndpointAllocations.layer,
          ManagedTunnelLimits.layer,
        ),
      ),
      Layer.provideMerge(RelayTokens.layer.pipe(Layer.provideMerge(CloudMintSigner.layer))),
      Layer.provideMerge(
        RelayDb.RelayTransactions.layer.pipe(
          Layer.provideMerge(Layer.succeed(RelayDb.RelayDb, db)),
        ),
      ),
      Layer.provideMerge(Layer.effect(RelayConfiguration.RelayConfiguration, loadSettings)),
      Layer.provideMerge(layerWebcrypto),
    );

    const layerApp = Layer.mergeAll(layerRelayApi.pipe(Layer.provide(layerHostRequestRateLimiter)), AccountDeletion.layerApi).pipe(
      Layer.provideMerge(RelayHttpApi.layerClientAuth),
      Layer.provideMerge(RelayHttpApi.layerDpopClientAuth),
      Layer.provideMerge(RelayHttpApi.layerEnvironmentAuth),
      Layer.provide(layerRuntime),
    );

    if (tunnelReleaseQueue !== undefined) {
      yield* Cloudflare.Queues.consumeQueueMessages<unknown>(
        tunnelReleaseQueue,
        {
          batchSize: 20,
          maxConcurrency: 3,
          maxRetries: 5,
          maxWaitTime: "5 seconds",
          retryDelay: "60 seconds",
          deadLetterQueue: yield* RelayTunnelReleaseDeadLetterQueue,
        },
        (stream) =>
          ManagedEndpointReleaseQueue.processBatch(stream).pipe(Effect.provide(layerRuntime)),
      );
    }

    yield* Cloudflare.Workers.cron(MAINTENANCE_CRON, () =>
      Effect.all(
        [
          ManagedEndpointReaper.ManagedEndpointReaper.pipe(
            Effect.flatMap((reaper) => reaper.sweep.pipe(Effect.timeout("55 seconds"))),
            Effect.tap((result) => Effect.logInfo("Managed tunnel inventory", result)),
            Effect.catchCause((cause) =>
              Cause.hasInterrupts(cause)
                ? Effect.interrupt
                : Effect.logWarning("Failed to list inactive managed tunnels", { cause }),
            ),
            Effect.withSpan("relay.cron.tunnel_reaper"),
          ),
          DpopProofs.DpopProofReplay.pipe(
            Effect.flatMap((dpopProofs) => dpopProofs.pruneExpired),
            Effect.catchCause((cause) =>
              Cause.hasInterrupts(cause)
                ? Effect.interrupt
                : Effect.logWarning("Failed to prune expired proof records", { cause }),
            ),
          ),
          HostRequests.HostRequests.pipe(
            Effect.flatMap((requests) => requests.pruneExpired),
            Effect.catchCause((cause) =>
              Cause.hasInterrupts(cause)
                ? Effect.interrupt
                : Effect.logWarning("Failed to prune expired host requests", { cause }),
            ),
          ),
          AccountDeletion.AccountDeletion.pipe(
            Effect.flatMap((accounts) => accounts.processPending.pipe(Effect.timeout("2 minutes"))),
            Effect.tap((result) =>
              result.failed > 0
                ? Effect.logError("Account deletions failed; retrying next sweep", result)
                : Effect.void,
            ),
            Effect.catchCause((cause) =>
              Cause.hasInterrupts(cause)
                ? Effect.interrupt
                : Effect.logError("Failed to process account deletions", { cause }),
            ),
          ),
        ],
        { concurrency: 3, discard: true },
      ).pipe(
        Effect.withSpan("relay.cron.prune_expired_state"),
        Observability.withSchemaErrorSpanAttributes,
        Effect.provide(layerRuntime),
      ),
    );

    const fetch = Layer.merge(
      Layer.mergeAll(
        HttpApiBuilder.layer(RelayApi, { openapiPath: "/openapi.json" }).pipe(
          Layer.provide(layerApp),
        ),
        HttpApiScalar.layer(RelayApi, { path: "/docs" }),
        RelayHttpApi.layerDocsRedirectRoute,
      ).pipe(
        Layer.provide([Etag.layerWeak, layerHttpPlatformNotSupported, RelayHttpApi.layerCors]),
      ),
      RelayHttpApi.layerNotFoundRoute,
    ).pipe(
      HttpRouter.toHttpEffect,
      Effect.provideService(HttpRouter.RouterConfig, RELAY_HTTP_ROUTER_CONFIG),
      withoutCapturedParentSpan,
      Effect.map((httpEffect) =>
        traceRelayHttpRequestWith(httpEffect, Layer.empty).pipe(
          Observability.withSchemaErrorSpanAttributes,
        ),
      ),
    );

    return { fetch };
  }).pipe(
    Effect.provide(
      Layer.empty.pipe(
        Layer.provideMerge(Cloudflare.Hyperdrive.ConnectBinding),
        Layer.provideMerge(Cloudflare.Workers.CronEventSourceLive),
        Layer.provideMerge(Cloudflare.Queues.WriteQueueBinding),
        Layer.provideMerge(Cloudflare.Queues.EventSourceLive),
        Layer.provideMerge(Cloudflare.Workers.RateLimitBinding),
        Layer.provideMerge(ManagedTunnelBinding.ManagedTunnelBinding),
        Layer.provideMerge(Cloudflare.DNS.ReadWriteDnsHttp),
        Layer.provideMerge(Cloudflare.Email.SendBinding),
        Layer.provideMerge(
          Alchemy.Telemetry.layer(Layer.succeed(HttpMiddleware.TracerDisabledWhen)(() => true)),
        ),
      ),
    ),
  ),
);

export default layer;
