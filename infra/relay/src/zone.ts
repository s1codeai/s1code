import * as Alchemy from "alchemy";
import { adopt } from "alchemy/AdoptPolicy";
import * as Cloudflare from "@alchemy.run/cloudflare";
import * as Config from "effect/Config";
import * as Effect from "effect/Effect";
import * as Option from "effect/Option";

import {
  PRODUCTION_STAGE,
  RELAY_ZONE_NAME,
  relayPublicDomainForStage,
} from "./deploymentConfig.ts";

function withLogicalId<Resource extends object>(resource: Resource, logicalId: string): Resource {
  return new Proxy(resource, {
    has: (target, property) => property === "LogicalId" || property in target,
    get: (target, property, receiver) =>
      property === "LogicalId" ? logicalId : Reflect.get(target, property, receiver),
  });
}

export const RelayDeploymentConfig = Effect.gen(function* () {
  const { stage } = yield* Alchemy.Stack;
  const zoneOwnerStage = yield* Config.NonEmptyString("S1CODE_RELAY_ZONE_OWNER_STAGE").pipe(
    Config.withDefault(PRODUCTION_STAGE),
  );
  const relayApiZoneName = yield* Config.NonEmptyString("S1CODE_RELAY_API_ZONE_NAME").pipe(
    Config.withDefault(RELAY_ZONE_NAME),
  );
  const managedEndpointZoneName = yield* Config.NonEmptyString(
    "S1CODE_RELAY_TUNNEL_ZONE_NAME",
  ).pipe(Config.withDefault(RELAY_ZONE_NAME));
  const relayPublicDomainOverride = yield* Config.String("S1CODE_RELAY_DOMAIN").pipe(
    Config.option,
    Config.map(
      Option.flatMap((value) => {
        const trimmed = value.trim();
        return trimmed ? Option.some(trimmed) : Option.none();
      }),
    ),
  );
  const relayPublicDomain = Option.getOrElse(relayPublicDomainOverride, () =>
    relayPublicDomainForStage(stage, relayApiZoneName),
  );

  return {
    stage,
    zoneOwnerStage,
    relayPublicDomain,
    relayPublicOrigin: `https://${relayPublicDomain}`,
    relayApiZoneName,
    managedEndpointZoneName,
  };
});

export const ManagedEndpointZone = RelayDeploymentConfig.pipe(
  Effect.flatMap(({ stage, zoneOwnerStage, managedEndpointZoneName }) =>
    stage === zoneOwnerStage
      ? Cloudflare.Zone.Zone("ManagedEndpointZone", { name: managedEndpointZoneName }).pipe(
          adopt(true),
        )
      : Cloudflare.Zone.Zone.ref("ManagedEndpointZone", {
          stage: zoneOwnerStage,
        }).pipe(Effect.map((zone) => withLogicalId(zone, "ManagedEndpointZone"))),
  ),
);

export const RelayApiZone = RelayDeploymentConfig.pipe(
  Effect.flatMap(({ stage, zoneOwnerStage, relayApiZoneName, managedEndpointZoneName }) =>
    relayApiZoneName === managedEndpointZoneName
      ? ManagedEndpointZone
      : stage === zoneOwnerStage
        ? Cloudflare.Zone.Zone("RelayApiZone", { name: relayApiZoneName }).pipe(adopt(true))
        : Cloudflare.Zone.Zone.ref("RelayApiZone", {
            stage: zoneOwnerStage,
          }),
  ),
);
