DO $baseline$
BEGIN
  CREATE TABLE "relay_account_deletions" (
    "user_id" varchar(255) PRIMARY KEY,
    "requested_at" varchar(64) NOT NULL,
    "attempts" integer DEFAULT 0 NOT NULL,
    "completed_at" varchar(64),
    "notify_email" varchar(320),
    "notify_failed_at" varchar(64)
  );
  CREATE TABLE "relay_dpop_proofs" (
    "thumbprint" varchar(128),
    "jti" varchar(255),
    "iat" integer NOT NULL,
    "expires_at" varchar(64) NOT NULL,
    "created_at" varchar(64) NOT NULL,
    CONSTRAINT "relay_dpop_proofs_pkey" PRIMARY KEY("thumbprint","jti")
  );
  CREATE TABLE "relay_environment_credentials" (
    "credential_id" varchar(64) PRIMARY KEY,
    "environment_id" varchar(191) NOT NULL,
    "environment_public_key" text NOT NULL,
    "credential_hash" varchar(191) NOT NULL,
    "revoked_at" varchar(64),
    "created_at" varchar(64) NOT NULL,
    "updated_at" varchar(64) NOT NULL
  );
  CREATE TABLE "relay_environment_links" (
    "user_id" varchar(191),
    "environment_id" varchar(191),
    "environment_label" text DEFAULT 'S1 Environment' NOT NULL,
    "environment_public_key" text NOT NULL,
    "endpoint_http_base_url" text NOT NULL,
    "endpoint_ws_base_url" text NOT NULL,
    "endpoint_provider_kind" varchar(32) NOT NULL,
    "managed_tunnels_enabled" boolean DEFAULT false NOT NULL,
    "created_by_device_id" varchar(191),
    "revoked_at" varchar(64),
    "created_at" varchar(64) NOT NULL,
    "updated_at" varchar(64) NOT NULL,
    CONSTRAINT "relay_environment_links_pkey" PRIMARY KEY("user_id","environment_id")
  );
  CREATE TABLE "relay_managed_endpoint_allocations" (
    "user_id" varchar(191),
    "environment_id" varchar(191),
    "hostname" text NOT NULL,
    "tunnel_id" varchar(191),
    "tunnel_name" text NOT NULL,
    "dns_record_id" varchar(191),
    "ready_at" varchar(64),
    "recovery_enabled_at" varchar(64),
    "recovery_environment_public_key" text,
    "tunnel_released_at" varchar(64),
    "origin" jsonb,
    "generation" integer DEFAULT 0 NOT NULL,
    "created_at" varchar(64) NOT NULL,
    "updated_at" varchar(64) NOT NULL,
    CONSTRAINT "relay_managed_endpoint_allocations_pkey" PRIMARY KEY("user_id","environment_id")
  );
  CREATE TABLE "relay_managed_tunnel_limits" (
    "user_id" varchar(191) PRIMARY KEY,
    "max_tunnels" integer NOT NULL,
    "created_at" varchar(64) NOT NULL,
    "updated_at" varchar(64) NOT NULL
  );
  CREATE TABLE "relay_upstream_api_pauses" (
    "api" varchar(64) PRIMARY KEY,
    "paused_until_ms" bigint NOT NULL
  );
  CREATE INDEX "idx_relay_account_deletions_pending" ON "relay_account_deletions" ("attempts","requested_at") WHERE "completed_at" is null;
  CREATE UNIQUE INDEX "idx_relay_environment_credentials_hash" ON "relay_environment_credentials" ("credential_hash");
  CREATE INDEX "idx_relay_environment_credentials_environment_key" ON "relay_environment_credentials" ("environment_id","environment_public_key","revoked_at");
  CREATE INDEX "idx_relay_environment_links_environment" ON "relay_environment_links" ("environment_id","revoked_at");
  CREATE UNIQUE INDEX "idx_relay_managed_endpoint_allocations_hostname" ON "relay_managed_endpoint_allocations" ("hostname");
  CREATE UNIQUE INDEX "idx_relay_managed_endpoint_allocations_tunnel_name" ON "relay_managed_endpoint_allocations" ("tunnel_name");
END;
$baseline$;
