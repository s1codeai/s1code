import {
  MAINTENANCE_CRON,
  RELAY_ZONE_NAME,
  relayPublicDomainForStage,
  relayResourceNameForStage,
} from "../src/deploymentConfig.ts";

const stage = process.argv[2];
const account = process.env.CLOUDFLARE_ACCOUNT_ID;
const token = process.env.CLOUDFLARE_API_TOKEN;
if (!stage || !account || !token) throw new Error("Stage and Cloudflare credentials are required.");

const name = relayResourceNameForStage("s1code-relay", stage);
const domain = relayPublicDomainForStage(stage, RELAY_ZONE_NAME);
const schedule = await fetch(
  `https://api.cloudflare.com/client/v4/accounts/${encodeURIComponent(account)}/workers/scripts/${encodeURIComponent(name)}/schedules`,
  {
    headers: { Authorization: `Bearer ${token}` },
    redirect: "error",
    signal: AbortSignal.timeout(15_000),
  },
);
if (!schedule.ok) throw new Error(`Cloudflare schedule lookup returned HTTP ${schedule.status}.`);
const result = await schedule.json() as {
  success: boolean;
  result?: { schedules?: Array<{ cron: string }> };
};
const schedules = result.result?.schedules?.map((entry) => entry.cron) ?? [];
if (!result.success || schedules.length !== 1 || schedules[0] !== MAINTENANCE_CRON) {
  throw new Error(`Unexpected maintenance schedules for ${name}: ${JSON.stringify(schedules)}`);
}
console.log(`${name} maintenance schedule verified: ${MAINTENANCE_CRON} UTC`);
const response = await fetch(`https://${domain}/health`, {
  redirect: "error",
  signal: AbortSignal.timeout(30_000),
});
if (!response.ok || (await response.json() as { ok?: boolean }).ok !== true) {
  throw new Error(`Relay health check failed with HTTP ${response.status}.`);
}
console.log(`${domain} health check passed.`);
