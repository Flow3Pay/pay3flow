# Backend deployment

## First rollout on an existing cluster

Build the four images from the selected revision and make them available to
all nodes first. The release tag is shared across the four repositories.
For a local k3s deployment, run the following loop on the build host.

```sh
for service in swap users otc b2b; do
  nerdctl --address /run/k3s/containerd/containerd.sock --namespace k8s.io build \
    -f deploy/service.Dockerfile --build-arg SERVICE="$service" \
    -t "localhost/pay3flow/$service:${IMAGE_TAG:?Set the release tag}" .
done
```

The migration flag takes a registry and tag in the legacy `REGISTRY/backend:TAG`
format. It expands that reference to four service images at render time. The release commands
below expect the split topology to exist. During migration keep the original
Deployment available for rollback. The following commands use the existing
namespace, database, Secret references and mounted configuration. Run them
from the repository root with a Kubernetes context for the target cluster.

```bash
set -euo pipefail
umask 077
namespace=pay3flow
image="localhost/pay3flow/backend:${IMAGE_TAG:?Set the built release tag}"
backup=$(mktemp -d)
kube() { kubectl -n "$namespace" "$@"; }
kube get deployment pay3flow-backend -o json > "$backup/backend.json"
kube get service pay3flow-backend -o json > "$backup/service.json"
ruby deploy/render.rb --split-backend "$image" < "$backup/backend.json" > "$backup/new.yaml"
kube apply --dry-run=server -f "$backup/new.yaml"
kube apply -f "$backup/new.yaml"
for role in swap users otc b2b gateway; do
  kube rollout status "deployment/pay3flow-$role" --timeout=10m
done
kube patch service pay3flow-backend --type=json -p='[{"op":"replace","path":"/spec/selector","value":{"app.kubernetes.io/name":"pay3flow-gateway"}}]'
```

Check the public `/health/ready`, `/api/otc/config`, `/openapi.json` and
WebSocket connections. Health readiness checks all four upstreams. Once
traffic has moved, drain the old pods and run
`kube scale deployment/pay3flow-backend --replicas=0` to stop the old workers.
Keep the overlap short, as with a rolling update. Update the host
[Caddyfile](Caddyfile) to include the hosted checkout path. The internal
[route table](backend.Caddyfile) is shared by the two deployment formats.
Apply [monitoring.yaml](monitoring.yaml) to scrape all four endpoints.

For a first-cutover rollback, restore the old replica count from the private
snapshot, wait for readiness, restore the selector and stop the new workers.

```bash
kube scale deployment/pay3flow-backend --replicas="$(jq .spec.replicas "$backup/backend.json")"
kube rollout status deployment/pay3flow-backend
kube patch service pay3flow-backend --type=json -p="$(jq -c '[{op:"replace",path:"/spec/selector",value:.spec.selector}]' "$backup/service.json")"
for role in b2b otc users swap gateway; do
  kube scale "deployment/pay3flow-$role" --replicas=0
done
```

Fresh installations can use `ruby deploy/render.rb` to render the full
manifest. Never apply a default full manifest over operator-managed secrets.
The gateway has no database credentials. SWAP owns migrations, provider
refresh and the ActivityPub key. The per-process pool limits are 24 for SWAP,
20 for OTC and 12 each for users and B2B. Budget a separate connection for
the Telegram listener and account for surge replicas and other database clients.

## Local checks

```sh
BASE_REF=upstream/master python3 experiments/backend-services.py
cargo build --bins
POSTGRES_BIN="$(pg_config --bindir)" python3 experiments/backend-processes.py
```

The first check uses PyYAML, Ruby, Compose and Caddy to exercise the rendered
resources and public routing against local fixtures. The second requires a
non-root user with PostgreSQL server binaries, Ruby and Caddy. It runs
the exchange smoke test on a temporary cluster and stops each trading
service in turn to verify the other servers keep handling requests.
Set `CADDY` or `COMPOSE` to use standalone executables. To test the event
bridge without Telegram credentials, set `OTC_TEST_DATABASE_URL` to a
dedicated test database and run the following command.

```sh
cargo test users_receives_otc_offers_over_postgres -- --ignored
```

For a migration rehearsal, point `BASE_REF` at a local commit from before
the split and `KUBEBUILDER_ASSETS` at the envtest directory containing
`etcd`, `kube-apiserver` and `kubectl` (tested with Kubernetes 1.33).
The check also uses Bash, OpenSSL, jq, Python 3 and Ruby.

```sh
BASE_REF=327f1536 KUBEBUILDER_ASSETS=/path/to/envtest bash experiments/k8s-api-check.sh
```

This starts a temporary API server on loopback with its own credentials.
It checks both database modes, applies the old manifest, switches the Service
to the gateway and back, and compares the five application Deployment specs
before and after a release rollback. It does not schedule Pods or pull images.

# Nix release commands

## PowerShell deploy (Windows workstation)

From Windows you can deploy the current committed revision without Nix:

```powershell
.\deploy\deploy.ps1
.\deploy\powershell\verify.ps1
.\deploy\powershell\rollback.ps1 -ImageTag live-YYYYMMDD-xxxxxxx
```

See [`powershell/README.md`](powershell/README.md). The production SSH key
lives git-ignored at `deploy\powershell\ssh\lefine_pro`.

The normal release workflow is defined in [`release.nix`](release.nix). Deploy,
verification and rollback use Nix entry points with declared tool dependencies;
they do not call the legacy Fish or Ruby deployment scripts.

```sh
nix run .#deploy
nix run .#verify
nix run .#rollback -- --image-tag RELEASE_TAG
```

Deploy requires a clean tracked checkout. It archives the selected commit,
builds the backend and frontend images on the existing Kubernetes host, saves
all five application deployment specifications and the ConfigMap in a private backup directory,
then rolls out SWAP, users, OTC, B2B and finally the frontend. It preserves deployment settings
and secret references. Readiness and public reference rates must pass before
release metadata is updated. A failure restores all five deployments and the prior
ConfigMap and waits for their rollouts.

Already built and tested images can be reused when their application source
matches the selected revision:

```sh
nix run .#deploy -- --reuse-images --revision COMMIT --image-tag RELEASE_TAG
```

The images use `localhost/pay3flow/SERVICE:RELEASE_TAG` for each of `swap`,
`users`, `otc`, `b2b` and `frontend`. Snapshots live under
`/var/lib/pay3flow/backups/RELEASE_TAG`; an existing snapshot is never overwritten.
Verification checks readiness, USD references for RUB/AMD/BYN/UAH/KZT, both
RUB/AMD sources, and frontend availability. Readiness retries for up to three
minutes so a slow control-plane or endpoint update does not trigger a rollback.
`rollback` requires an explicit tag.

SSH normally uses the workstation's existing key or agent. The environment
variables `PAY3FLOW_DEPLOY_HOST`, `PAY3FLOW_DEPLOY_USER`, `PAY3FLOW_NAMESPACE`,
and `PAY3FLOW_PUBLIC_URL` override the production defaults. Environments that
hold the deploy key in an SSH container can use the Nix-defined transport:

```sh
PAY3FLOW_SSH_CONTAINER=hive-mind-hive-mind:latest \
PAY3FLOW_SSH_KEY_DIRECTORY=/home/lion/.ssh \
nix run .#verify
```

The host's existing Kubernetes services, database, Redis, TLS routing and secrets
must already exist. This command only updates Pay3flow's deployment images and
release metadata. The backend retains its normal schema checks at startup; this command does not
move databases or activate a host-wide NixOS configuration.
The flake exposes only Nix-defined release tools; `nix run` defaults to the
read-only verifier. Legacy `render-manifests` and `deploy-k8s` entry points are
retired. The `deploy-watch` entry point is a compatibility alias for `deploy`, which
streams build and rollout output directly.

## Legacy bootstrap and monitoring reference

The material below describes the older bootstrap tools and monitoring setup.
Its Fish/Ruby deployment commands are superseded by the Nix commands above.

# k3s deployment

The Ruby renderer includes SWAP, users, OTC, B2B, the API gateway, the
SvelteKit frontend and optional in-cluster PostgreSQL and Redis. The local
Compose integration with `fmatch` is outside this deployment.

## Prerequisites

- Nix with flakes enabled.
- A configured `kubectl` context pointing at the target k3s cluster.
- An OCI registry reachable by the cluster and by the Kaniko Jobs.
- A dynamic storage provisioner. k3s's default `local-path` provisioner is
  used by default.
- An Ingress controller, normally the Traefik controller bundled with k3s.

Create the namespace and registry pull/push secret before using the deployment
app. The same registry secret is mounted by Kaniko and used as an image pull
secret by the application Pods:

```sh
kubectl create namespace pay3flow
kubectl -n pay3flow create secret docker-registry pay3flow-registry \
  --docker-server=registry.example.com \
  --docker-username="$REGISTRY_USERNAME" \
  --docker-password="$REGISTRY_PASSWORD"
```

The rendered manifests use `registry.example.invalid/pay3flow` and
`pay3flow.example.invalid` as safe placeholders. Set the deployment variables
before rendering or deploying:

```sh
export PAY3FLOW_IMAGE_REGISTRY=registry.example.com/team/pay3flow
export PAY3FLOW_IMAGE_TAG="$(git rev-parse --short=12 HEAD)"
export PAY3FLOW_INGRESS_HOST=pay3flow.lefine.pro
# Leave empty when Caddy terminates TLS on the production host.
export PAY3FLOW_INGRESS_TLS_SECRET=''
export PAY3FLOW_JWT_SECRET='replace-with-a-long-random-value'
export PAY3FLOW_SECRETS_KEY='replace-with-application-key-material'
export PAY3FLOW_ADMIN_TOKEN='replace-with-a-random-admin-token'
export PAY3FLOW_NEAR_INTENTS_JWT='replace-with-the-NEAR-Intents-JWT'
export PAY3FLOW_BESTCHANGE_API_KEY='replace-with-the-BestChange-API-key'
# Optional partner credential; leave empty for the public Symbiosis API tier.
export PAY3FLOW_SYMBIOSIS_PARTNER_ID=''
export PAY3FLOW_POSTGRES_PASSWORD='replace-with-a-random-database-password'
export PAY3FLOW_AP_REQUIRE_SIGNATURES='true'
export PAY3FLOW_P2P_FMATCH_STALE_SECS='900'

# Lefine's production Fmatch actor. The dedicated Pay3Flow deployment does not
# run a second Fmatch instance.
export PAY3FLOW_FMATCH_INBOX='https://lefine.pro/inbox/actra'
export PAY3FLOW_FMATCH_ACTOR_ID='https://lefine.pro/actors/actra'
```

The `PAY3FLOW_*` values above are inputs to the manifest renderer. The backend
Pod does not receive these non-secret settings as environment variables; the
renderer writes them into the `config.toml` ConfigMap mounted at `/app/config.toml`.
Database, Redis, JWT, encryption, admin, BestChange, Symbiosis, and NEAR Intents credentials remain
Kubernetes Secret environment variables.

## One-command production deploy

The Flake's production Fish app builds immutable images in the host's k3s
containerd namespace. Deploying the current committed revision is one command:

```sh
nix run .#deploy
```

The command requires a clean Git worktree and existing SSH access to the
production host. It connects to `root@195.123.218.200` by default. It stages a
credential-free release, builds the four Rust images in sequence alongside the frontend,
verifies all five images, rolls out the five Deployments, rolls back their
images if readiness fails, and checks the public home, health, and provider
endpoints. See `nix run .#deploy -- --help` for host, identity, namespace, URL,
and image-tag overrides.

After a successful rollout, and only after the public route checks pass, the
command trims the artifacts that every build leaves behind:

- source release directories (`PAY3FLOW_KEEP_RELEASES`, default `2`),
- BuildKit records older than `PAY3FLOW_BUILDCACHE_KEEP` (default `72h`), so the
  cache used by the latest builds survives and the next build stays
  incremental while superseded per-commit layers are removed,
- local `live-` image tags beyond the newest `PAY3FLOW_KEEP_IMAGE_TAGS`
  (default `2`, so the image needed for a rollback survives).

Cleanup never fails a deploy that already rolled out; problems print a warning.
Set `PAY3FLOW_BUILDCACHE_KEEP` above your usual deploy cadence if you deploy
less often than every three days. The BuildKit daemon is discovered
automatically; set `PAY3FLOW_BUILDKIT_ADDR=unix:///run/buildkit/buildkitd.sock`
when `buildctl` cannot locate it. Without `buildctl` on the host the cache
prune is skipped with a warning.

### Watch the deploy in real time

The deploy command builds the five images on the host and redirects their output to
`/tmp/pay3flow-backend-REV.log` and `/tmp/pay3flow-frontend-REV.log`. Use the
wrapper to follow those logs while the deploy runs:

```sh
nix run .#deploy-watch
```

It prints deploy steps with timestamps, prefixes streamed build lines with
`[backend]` and `[frontend]`, follows the rollout and verification, and exits
with the deploy status. Arguments are forwarded to the deploy script, so
`nix run .#deploy-watch -- --help` shows the deploy options. The deploy-related
environment variables (`PAY3FLOW_DEPLOY_HOST`, `PAY3FLOW_DEPLOY_USER`,
`PAY3FLOW_DEPLOY_IDENTITY_FILE`, `PAY3FLOW_IMAGE_TAG`) work the same way.
`PAY3FLOW_WATCH_LOG_DIR` changes the remote log directory and
`PAY3FLOW_WATCH_DEPLOY_COMMAND` replaces the command that is run (for example,
`nix run .#deploy`).

Application Pods use `ndots:1` and `single-request-reopen` so external provider
API names resolve before cluster search suffixes and A/AAAA lookups do not
share a socket. Kubernetes service names still use the cluster DNS search list.

The cluster and `pay3flow-secrets` must already be bootstrapped. In particular,
the Secret must contain `BESTCHANGE_API_KEY`; `SYMBIOSIS_PARTNER_ID` may be
omitted or empty for the public API tier. `.env` is never copied to the
host.

## Aurora widget runtime key

The Aurora standalone NEAR Intents widget reads
`PUBLIC_AURORA_INTENTS_API_KEY` from the frontend Node process through SvelteKit's
`$env/dynamic/public`. Its browser integration key comes from
[Aurora Widget Studio](https://studio.aurora.dev/) and is distinct from the
backend-only `NEAR_INTENTS_JWT` used by the 1Click adapter.

Provision `PUBLIC_AURORA_INTENTS_API_KEY` in the existing `pay3flow-secrets`
Secret using the deployment's private secret-management process. Reference it
from the `frontend` container's environment:

```yaml
env:
  - name: PUBLIC_AURORA_INTENTS_API_KEY
    valueFrom:
      secretKeyRef:
        name: pay3flow-secrets
        key: PUBLIC_AURORA_INTENTS_API_KEY
```

Apply this alongside the existing frontend environment settings. The live
image-patch deployment preserves configured environment entries. When using the
separate rendered-manifest path, carry this reference in the frontend Deployment
overlay as well. After changing a Secret value, restart the frontend and wait
for readiness so the new process receives it. Do not print Secret values in
rollout evidence.

Local development uses ignored `pay3flow-svelte-frontend/.env.local`. These files
are excluded from the frontend image build context. Merely copying such a file
to a release directory does not configure the running production process.

## Multi-chain wallet endpoints

The production image-patch deploy configures the frontend runtime with
`PUBLIC_SOLANA_RPC_URL`, `PUBLIC_SUI_RPC_URL`, `PUBLIC_APTOS_RPC_URL`,
`PUBLIC_TON_API_URL`, and `PUBLIC_TONCONNECT_MANIFEST_URL`. Defaults match the
frontend example environment and the manifest is served from
`/tonconnect-manifest.json`. Override them with the corresponding
`PAY3FLOW_PUBLIC_*` variables when invoking `nix run .#deploy`; these are
public endpoints, not credentials.

The rendered Kubernetes manifest provides the same defaults and can be
overridden with `PAY3FLOW_PUBLIC_*` variables when rendering it. The bundled
TON Connect manifest uses `https://pay3flow.lefine.pro`; for another public
domain, serve an updated manifest whose `url` and `iconUrl` match that domain
and set `PAY3FLOW_PUBLIC_TONCONNECT_MANIFEST_URL` accordingly.

## Frontend build behavior

For GNK/USDT trading, see [HEX Gonka setup](../docs/hex-gonka.md). Execution
requires `HEX_TRADING_ENABLED=true` on the backend and a browser-compatible
`PUBLIC_HOT_KIT_API_KEY` on the frontend. The image-patch deploy preserves existing
environment settings; the rendered manifest supplies an optional HOT Secret
reference and defaults HEX execution to disabled.

PowerShell, Nix and the rendered manifest default to
`https://solana-rpc.publicnode.com` for browser Solana reads. Use
`PAY3FLOW_PUBLIC_SOLANA_RPC_URL` to select another browser-compatible endpoint.
Check existing overrides when upgrading.

For WalletConnect on Solana and EVM, set `PAY3FLOW_PUBLIC_REOWN_PROJECT_ID`
when rendering the manifest. The renderer omits the key for an empty value.
For image-only rollouts, provision `PUBLIC_REOWN_PROJECT_ID` in the
`pay3flow-secrets` Secret before deploying. Both rollout scripts reference
that optional key. Use a project for this site and allow its exact origin
in Reown. Restart the frontend after changing the Secret and check for
WalletConnect alongside the installed Solana wallets. Without an ID,
injected wallets remain available. Never commit a project ID.

Live deployment uses [`frontend-runtime/Dockerfile`](frontend-runtime/Dockerfile) with the
frontend directory as its build context. Its dependency and builder stages
match the frontend Dockerfile, allowing application build-cache reuse. The
runner installs the production dependencies into a fresh Node 24 image
(`pnpm install --frozen-lockfile --prod`) and, in the same layer, drops
declaration files, source maps, build info and the raw Material Symbols SVG
source packages. Generated
JavaScript, JSON, CSS, native modules and licenses remain, as do the compiled
React icons and built client assets. Installing dependencies in the final layer
avoids a cross-stage copy of the dependency tree, which rewrote tens of
thousands of small files and dominated the build time on the production host.

The builder allows a 6 GiB Node heap. DejaVu fonts, compression and frontend
metrics remain part of the runtime image. The frontend-directory Dockerfile
retains the full dependency tree for the general Compose/local build path.

If a cold release appears quiet, inspect `/tmp/pay3flow-backend-REV.log` and
`/tmp/pay3flow-frontend-REV.log` on the host, where `REV` is the seven-character
revision. Distinguish pnpm/Vite work, image export and containerd import from
Kubernetes rollout. Verify image IDs and revision annotations before declaring
the release complete; retain the database backup and previous image tags.

## Deploy with in-cluster PostgreSQL and Redis via a registry

The deployment app deletes and recreates all five build Jobs on each run, then
waits for all images, restarts the application Deployments, and waits for their rollouts.
Application Pods always pull the requested image tag, so rebuilding a reused
development tag cannot leave an older backend running:

```sh
ruby deploy/deploy.rb
```

For inspection without applying anything:

```sh
ruby deploy/render.rb > /tmp/pay3flow.yaml
kubectl apply --dry-run=client -f /tmp/pay3flow.yaml
```

The image build Jobs clone `master` by default. Set
`PAY3FLOW_SOURCE_REVISION="$(git rev-parse HEAD)"` for a reproducible deployment,
or override `PAY3FLOW_SOURCE_REPOSITORY` and the revision when deploying a fork
or another commit.

## Use external PostgreSQL and Redis

Use the separate external configuration example in
[`deploy/external.env.example`](external.env.example), or export the same
variables before rendering:

```sh
export PAY3FLOW_DATABASE_MODE=external
export PAY3FLOW_DATABASE_URL='postgres://user:password@db.example.com:5432/pay3flow?sslmode=require'
export PAY3FLOW_REDIS_URL='rediss://:password@redis.example.com:6379'
ruby deploy/deploy.rb
```

In external mode the application manifest does not include PostgreSQL or Redis
resources at all. In-cluster services are rendered only when
`PAY3FLOW_DATABASE_MODE=in-cluster`.

## TLS and routing

The Ingress routes `/api`, `/ws`, `/health`, `/metrics`, ActivityPub paths,
`/routing`, `/pay`, `/scalar` and `/openapi.json` to the gateway. Other
paths go to the frontend. Leaving
`PAY3FLOW_PUBLIC_API_URL` empty makes the frontend use the browser's current
origin, including WebSocket scheme conversion.

On the Lefine production host, k3s runs without Traefik and Caddy terminates
TLS. Apply [`Caddyfile`](Caddyfile) to the host's Caddy configuration after
deploying the manifests. The backend and frontend Services are NodePorts
`30081` and `30080`, respectively, so Caddy can route the public hostname to
the correct service.

## Pay3Flow monitoring

For a read-only OTC launch inspection against the running production stack:

```sh
python3 scripts/otc_preflight.py --ssh root@195.123.218.200 --output /tmp/otc-preflight.json
```

The command checks public availability, the mounted OTC configuration, persistent
pause controls, recent observer scans, existing obligations, secret lengths and
Ethereum RPC connectivity from the server. It emits a redacted JSON report and
exits nonzero for failed checks. It never enables trading, sends funds or changes
cluster resources. Wallet ownership, relay delivery, independent provider
operation and actual settlement still require verification.

### Runtime OTC configuration

`pay3flow-otc-wallet-config` is mounted at `/app/otc-wallet.json`; the OTC JSON
is not baked into the backend image. Change `min_usdt` or any other OTC field
without rebuilding images:

```sh
scripts/otc_config.sh get /tmp/otc-wallet.json
# edit /tmp/otc-wallet.json, then:
scripts/otc_config.sh apply /tmp/otc-wallet.json
```

The script validates the JSON, updates the ConfigMap, and restarts all four backend
Deployments so their pods mount the updated file. The same change can be made
manually with `kubectl -n pay3flow create configmap pay3flow-otc-wallet-config
--from-file=otc-wallet.json=<file> --dry-run=client -o yaml | kubectl apply -f -`
followed by a rollout restart of `pay3flow-swap`, `pay3flow-users`, `pay3flow-otc` and `pay3flow-b2b`.

To replace the old Solana mainnet pair that differs only by
`?client=secondary`, prepare a separate copy before applying it.

```sh
umask 077
dir=$(mktemp -d)
scripts/otc_config.sh get "$dir/original.json"
scripts/otc_config.sh solana "$dir/original.json" "$dir/otc-wallet.json"
# Review both providers and their quotas before the restart.
scripts/otc_config.sh apply "$dir/otc-wallet.json"
```

The offline `solana` step copies only `p2p_chain_rpcs.solana` from
[`otc.example.json`](../otc/otc.example.json). It refuses to overwrite a
custom pair or an existing output file. Outside demo mode, `apply` requires
two distinct HTTPS hosts when Solana is configured. Check that the operators
are independent. Both must serve finalized mainnet transactions. The example
uses Pocket Network first for `getTokenAccountsByOwner`. PublicNode serves
account and transaction reads but requires a token for indexed owner queries.
Use a server-side endpoint with indexed access for balance failover. Keep
private URLs out of frontend variables and source control.

Each backend process exposes Prometheus metrics at `/metrics`. The public
path reaches SWAP. Scrape each internal service for complete coverage. The optional monitoring
stack in [`monitoring.yaml`](monitoring.yaml) adds Prometheus, Grafana,
PostgreSQL and Redis exporters, Loki, and Alloy. It provisions the Pay3Flow
overview and logs dashboards. Create
the Grafana admin Secret once, then apply the manifest:

```sh
kubectl create namespace pay3flow-monitoring --dry-run=client -o yaml | kubectl apply -f -
kubectl -n pay3flow-monitoring create secret generic pay3flow-grafana-admin \
  --from-literal=admin-user=admin \
  --from-literal=admin-password='choose-a-strong-password'
database_url=$(kubectl -n pay3flow get secret pay3flow-secrets -o jsonpath='{.data.DATABASE_URL}' | base64 -d)
database_url=${database_url/@pay3flow-postgres:/@pay3flow-postgres.pay3flow.svc.cluster.local:}
if [[ "$database_url" == *pay3flow-postgres* && "$database_url" != *sslmode=* ]]; then
  database_url="${database_url}?sslmode=disable"
fi
kubectl -n pay3flow-monitoring create secret generic pay3flow-postgres-exporter \
  --from-literal=DATA_SOURCE_NAME="$database_url" \
  --dry-run=client -o yaml | kubectl apply -f -
kubectl apply -f deploy/monitoring.yaml
```

The PostgreSQL exporter Secret must use the same database URL as the
`pay3flow-secrets` Secret. Grafana is served at `/grafana/` after applying the
matching `Caddyfile`; the dashboard is provisioned automatically as
`Pay3Flow overview`.

`Pay3Flow logs` shows the backend and frontend server container logs. Alloy
collects the four Rust services and the frontend from the `pay3flow` namespace and sends them
to the in-cluster Loki service. Loki keeps logs for seven days on a persistent
volume. The dashboard does not include browser console messages. Alloy can
read retained logs from running Pods, but it cannot backfill logs from Pods
that Kubernetes has already removed.

The dashboard shows distinct pseudonymous browser IDs, registered accounts,
and swap route searches during the last rolling hour. Searches include manual
and automatic refreshes, so they measure swap form activity rather than
completed exchanges. One person can have several browser IDs. Pay3Flow cannot
verify whether an exchange opened in an external service completed.

After changing the monitoring manifest, apply it and restart Grafana to load
provisioned datasources and dashboards:

```sh
kubectl apply -f deploy/monitoring.yaml
kubectl -n pay3flow-monitoring rollout restart deployment/pay3flow-grafana
kubectl -n pay3flow-monitoring rollout status deployment/pay3flow-grafana
```

The backend creates its schema on startup. Back up external or persistent data
before changing image revisions, and do not use the development secret values
for real users or funds.

Optional DEX quotes use `PAY3FLOW_ZEROX_API_KEY` and `PAY3FLOW_BARTER_API_KEY`
in the rendered Secret. Existing deployments may add `ZEROX_API_KEY` and
`BARTER_API_KEY` to `pay3flow-secrets`; both references are optional. Empty keys
keep these providers visible as catalog entries without advertising live quotes.

Crypto Office swap discovery and indicative quotes use `CRYPTO_OFFICE_PUBLIC_KEY`
and `CRYPTO_OFFICE_SECRET_KEY` in `pay3flow-secrets`. The renderer accepts the same
names prefixed with `PAY3FLOW_`; live deployment preserves the existing Secret
and mounts both keys as optional. The backend generates fresh IP-bound tokens
following the official Crypto Office PHP example. Whitelist its public egress IP.
Restart the backend after provisioning keys. With no credentials the provider
remains catalog-only. `CRYPTO_OFFICE_API_TOKEN` remains a legacy fallback when
neither key is configured; a partial key pair is an error.
