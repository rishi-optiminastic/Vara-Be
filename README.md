# Vara Backend (Rust)

Axum + sqlx HTTP backend for the Vara DSP/SSP. Frontend ([../fe](../fe)) proxies
`/api/*` here at runtime via `next.config.mjs` rewrites.

## Quick start

```bash
cp .env.example .env          # fill in DATABASE_URL + BETTER_AUTH_SECRET
cargo run                     # serves on 127.0.0.1:8000
```

Or with `just`:

```bash
just dev      # cargo-watch reload (cargo install cargo-watch)
just check    # type-check
just ci       # fmt-check + clippy + test (run before pushing)
```

## Required environment

| Var | Purpose |
|---|---|
| `DATABASE_URL` | Postgres connection (pooled URL on Neon) |
| `BETTER_AUTH_SECRET` | Must match the value in `fe/.env.local` so session cookies issued by Next.js validate here |
| `NEXT_PUBLIC_APP_URL` | CORS allowed origin |
| `BIND_ADDR` | Default `127.0.0.1:8000`. Use `0.0.0.0:8000` in containers |
| `RUST_LOG` | tracing filter, e.g. `info,sqlx=warn` |
| `LOG_FORMAT` | `json` for prod log aggregation, anything else = pretty |

See [`.env.example`](./.env.example) for the canonical template.

## Money

Every stored amount is INR micros (`BIGINT`, 1 ₹ = 1,000,000 micros). Request bodies take
rupees as decimals in `*Inr` fields (e.g. `budgetInr`, `bidInr`); responses return the raw
`*Micros` integers.

## Endpoints

| Path | Method | Auth | Notes |
|---|---|---|---|
| `/healthz` | GET | none | Liveness — process up |
| `/readyz` | GET | none | Readiness — pings DB; 503 if unreachable |
| `/api/campaigns` | GET/POST | advertiser | |
| `/api/campaigns/:id` | GET/PATCH/DELETE | advertiser | |
| `/api/campaigns/:id/metrics` | GET | advertiser | `?days=30` (1–365) |
| `/api/campaigns/:id/targeting` | PUT | advertiser | upsert |
| `/api/ad-groups` `[/:id]` | CRUD | advertiser | |
| `/api/creatives` `[/:id]` | POST/DELETE | advertiser | |
| `/api/onboarding` | POST | advertiser | |
| `/api/early-access` | POST | none | |
| `/api/wallet` | GET | advertiser | prepaid INR balance + recent transactions |
| `/api/ssp/placements` `[/:id]` | CRUD | publisher | |
| `/api/ssp/onboarding` | POST | session | |
| `/api/ssp/payouts` | POST | publisher | request payout: `{ amountInr }` (min ₹500) → PENDING payout |
| `/api/ssp/payouts/:id/confirm` | POST | publisher | optional `{ reference }` (bank/UPI ref) → CONFIRMED |
| `/api/page/{dsp,ssp}/...` | GET | advertiser/publisher | aggregated payloads for fe Server Components |
| `/api/me/{dsp,ssp}` | GET | advertiser/publisher | |

## Architecture (1-min tour)

```
src/
├── main.rs          # boot: env, pool, router, graceful shutdown
├── config.rs        # env → typed Config
├── state.rs         # shared AppState (cloned per request)
├── error.rs         # AppError + IntoResponse
├── enums.rs         # Postgres enum ↔ Rust enum (hand-rolled to handle
│                    #   Prisma's case-preserved type names)
├── entities.rs      # FromRow structs for every table
├── auth.rs          # session cookie → SessionCtx / AdvertiserCtx / PublisherCtx
├── routes.rs        # path → handler wiring
├── helpers/         # get_or_create, wallet escrow, money (INR micros), validation
├── dto/             # request bodies + validate()
└── handlers/        # endpoint functions
```

The auth model: Next.js (Better Auth) issues cookies. The Rust backend reads the
`better-auth.session_token` cookie, splits on `.`, looks the token up in the
`session` table, joins `user`. There's no separate auth secret negotiation — the
session token IS the secret.

## Schema

The Postgres schema is owned by Prisma in [`../fe/prisma/schema.prisma`](../fe/prisma/schema.prisma).
The Rust backend only reads it. To change schema:

1. Edit `fe/prisma/schema.prisma`
2. From `fe/`: `pnpm prisma migrate dev --name <change>`
3. Update Rust [`entities.rs`](src/entities.rs), [`enums.rs`](src/enums.rs), and any handlers that touch the column

⚠ **Array columns must be `NOT NULL DEFAULT '{}'`.** sqlx can't decode NULL into
`Vec<T>`. The current schema has these defaults applied at the DB level — if a
new array column is added, run:

```sql
ALTER TABLE foo ALTER COLUMN bar SET DEFAULT '{}', ALTER COLUMN bar SET NOT NULL;
```

## Logging & tracing

- `RUST_LOG=info,sqlx=warn` is the default filter.
- `LOG_FORMAT=json` switches to structured JSON output (use this in prod).
- Every request gets an `x-request-id` (UUIDv4) attached and propagated back on
  the response. Use this to correlate traces in your log aggregator.

## Graceful shutdown

The server listens for `SIGINT` (Ctrl-C) and `SIGTERM`. On either signal it
stops accepting new connections and waits for in-flight requests to finish.
This is wired up so containers terminate cleanly.

## Docker

```bash
docker build -t vara-be .
docker run --rm -p 8000:8000 --env-file .env vara-be
```

The image:
- Multi-stage build (Rust 1.88 builder → debian-slim runtime, ~50 MB)
- Runs as non-root user `app` (uid 10001)
- Uses `tini` as PID 1 to forward signals
- Built-in `HEALTHCHECK` hits `/healthz`

## CI

[`.github/workflows/ci.yml`](.github/workflows/ci.yml) runs three jobs in
parallel on every push and PR touching `be/**`:

- `fmt` — `cargo fmt --check`
- `clippy` — `cargo clippy -- -D warnings`
- `build-test` — `cargo build && cargo test`

These are the same checks `just ci` runs locally.

## Conventions to follow

These keep the codebase consistent and prevent the bugs I've already hit:

1. **One handler per route, one DB table per `entities.rs` struct.** Don't bundle.
2. **All endpoints return `AppResult<Json<...>>` or `AppResult<(StatusCode, Json<...>)>`.**
   Errors propagate via `?`. Never return raw `Response`.
3. **Validate request bodies via `impl Foo { fn validate(&self) -> AppResult<()> }`.**
   Call it as the first line of the handler.
4. **Wrap multi-statement writes in `state.db.begin()` + `tx.commit()`.** sqlx
   rolls back on drop if you don't commit.
5. **Use `.naive_utc()` when binding `DateTime<Utc>` to sqlx.** Prisma's
   `DateTime` is `timestamp` (no tz) in Postgres, not `timestamptz`.
6. **camelCase columns require `#[sqlx(rename = "camelName")]` on entity fields.**
   Same with `#[serde(rename = "camelName")]` so JSON matches the TS clients.
7. **Postgres enum types are CamelCase and must use the `pg_enum!` macro in
   [enums.rs](src/enums.rs).** Don't `#[derive(sqlx::Type)]` directly — see the
   comment in that file for why (`regtype` lookup case sensitivity).
8. **No `unsafe` code.** Forbidden by `Cargo.toml [lints.rust]`.
9. **No `unwrap()` / `expect()` outside `main.rs` startup.** Both are warned by
   clippy. In handlers, propagate errors with `?`.
10. **Keep the auth boundary at extractors.** If a route needs an advertiser,
    its signature takes `ctx: AdvertiserCtx` — never re-auth inside handlers.

## Adding a new endpoint

1. Pick / create a DTO in [`src/dto/`](src/dto/) with `#[derive(Deserialize)]` and a `validate()` method.
2. Pick / create a handler in [`src/handlers/`](src/handlers/) with one of the auth contexts as a parameter.
3. Wire the route in [`src/routes.rs`](src/routes.rs).
4. If the response shape is shared across endpoints, add it to [`src/entities.rs`](src/entities.rs).
5. `just ci` before pushing.

## Adding a new DB table

1. Edit `fe/prisma/schema.prisma`, run `pnpm prisma migrate dev` in `fe/`.
2. Add a `FromRow` struct in [`src/entities.rs`](src/entities.rs) with `#[sqlx(rename)]` on every camelCase column and `#[serde(rename)]` for the JSON shape.
3. If it has array columns, ensure they're `NOT NULL DEFAULT '{}'` in the DB (see Schema section).
4. Use it in handlers via `sqlx::query_as::<_, MyType>(...)`.
