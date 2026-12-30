#Requires -Version 5.1
<#
.SYNOPSIS
    Deploy the current committed revision to production from Windows/PowerShell.

.DESCRIPTION
    PowerShell port of `nix run .#deploy` (deploy/release.nix). It:
      1. resolves the revision (HEAD by default) and requires a clean tree
      2. streams `git archive <revision>` to /root/pay3flow-releases/<revision>
      3. builds backend + frontend images on the host with nerdctl
         (skip with -ReuseImages when the images already exist for the tag)
      4. snapshots all application deployments + ConfigMap to
         /var/lib/pay3flow/backups/<image_tag> (never overwritten)
      5. patches all application deployments, waits for rollout + public readiness
      6. verifies readiness, fiat benchmarks and the frontend home page
      7. on any failure restores the snapshot and waits for rollout

    Defaults match the Nix flow: host 195.123.218.200, user root,
    namespace pay3flow, public URL https://pay3flow.lefine.pro.
    Override with PAY3FLOW_DEPLOY_HOST / PAY3FLOW_DEPLOY_USER /
    PAY3FLOW_NAMESPACE / PAY3FLOW_PUBLIC_URL / PAY3FLOW_DEPLOY_IDENTITY_FILE
    or the parameters below.

.EXAMPLE
    .\deploy\deploy.ps1
    Deploys HEAD.

.EXAMPLE
    .\deploy\deploy.ps1 -Revision <full-40-char-sha> -ReuseImages
    Reuses already-built images for an explicit revision.

.EXAMPLE
    .\deploy\deploy.ps1 -ImageTag live-20261210-abc1234
    Explicit image tag (default: live-<utc-date>-<short-revision>).
#>
[CmdletBinding()]
param(
    [string]$Revision,
    [string]$ImageTag,
    [switch]$ReuseImages,
    [string[]]$ExtraBuildArgs
)

$ErrorActionPreference = "Stop"
Set-StrictMode -Version Latest
Import-Module (Join-Path $PSScriptRoot "powershell\Pay3Flow.Deploy.psm1") -Force

# --- resolve revision & require a clean tracked tree -----------------------
$cfg = Get-DeployConfig
$git = (Get-Command git.exe -ErrorAction Stop).Source

if (-not $Revision) { $Revision = "HEAD" }
$revisionFull = (& $git -C $cfg.RepoRoot rev-parse $Revision).Trim()
if ($LASTEXITCODE -ne 0 -or $revisionFull -notmatch "^[a-f0-9]{40}$") {
    throw "Cannot resolve revision '$Revision' to a full commit SHA."
}
$revisionShort = $revisionFull.Substring(0, 7)

$dirty = & $git -C $cfg.RepoRoot status --porcelain --untracked-files=no
if ($dirty) {
    throw "Working tree has uncommitted tracked changes - commit or stash them before deploying.`n$dirty"
}

# Application source must match the revision being deployed; committing is
# still allowed after the build as long as the backend/frontend source did
# not move (mirrors the Nix script).
& $git -C $cfg.RepoRoot diff --quiet $revisionFull HEAD -- swap otc b2b users core Cargo.toml Cargo.lock deploy/service.Dockerfile deploy/frontend-runtime pay3flow-svelte-frontend config.toml
if ($LASTEXITCODE -ne 0) {
    throw "backend/frontend source changed since $revisionShort - deploy a newer revision or revert the difference."
}

if (-not $ImageTag) {
    $ImageTag = "live-{0}-{1}" -f (Get-Date).ToUniversalTime().ToString("yyyyMMdd"), $revisionShort
}
if ($ImageTag -notmatch "^[A-Za-z0-9_][A-Za-z0-9_.-]{0,127}$") {
    throw "Invalid image tag: $ImageTag"
}

Test-DeployKey -KeyFile $cfg.KeyFile
Write-Step "Target: $($cfg.User)@$($cfg.Host)  namespace=$($cfg.Namespace)  public=$($cfg.PublicUrl)"
Write-Step "Revision: $revisionFull  tag: $ImageTag  reuseImages: $ReuseImages"

$releaseDir = "/root/pay3flow-releases/$revisionFull"

if (-not $ReuseImages) {
    Write-Step "Streaming source archive to $releaseDir"
    Send-ReleaseArchive -Config $cfg -Revision $revisionFull -RemoteDir $releaseDir

    foreach ($service in @("swap", "users", "otc", "b2b")) {
      Write-Step "Building $service image: localhost/pay3flow/${service}:$ImageTag"
      Invoke-RemoteChecked -Config $cfg -Arguments @(
          "cd '$releaseDir' && nerdctl --address /run/k3s/containerd/containerd.sock --namespace k8s.io build --progress plain -f deploy/service.Dockerfile --build-arg SERVICE=$service -t 'localhost/pay3flow/${service}:$ImageTag' ."
      )
    }

    Write-Step "Building frontend image: localhost/pay3flow/frontend:$ImageTag"
    Invoke-RemoteChecked -Config $cfg -Arguments @(
        "cd '$releaseDir/pay3flow-svelte-frontend' && nerdctl --address /run/k3s/containerd/containerd.sock --namespace k8s.io build --progress plain -f '../deploy/frontend-runtime/Dockerfile' -t 'localhost/pay3flow/frontend:$ImageTag' ."
    )
}
else {
    Write-Step "Reusing existing images for tag $ImageTag"
}

# --- remote rollout: snapshot, patch, wait, verify, auto-restore ------------
Write-Step "Rolling out on the host (with automatic restore on failure)"
$solanaRpc  = $(if ($env:PAY3FLOW_PUBLIC_SOLANA_RPC_URL) { $env:PAY3FLOW_PUBLIC_SOLANA_RPC_URL } else { "https://solana-rpc.publicnode.com" })
$suiRpc     = $(if ($env:PAY3FLOW_PUBLIC_SUI_RPC_URL) { $env:PAY3FLOW_PUBLIC_SUI_RPC_URL } else { "https://fullnode.mainnet.sui.io:443" })
$aptosRpc   = $(if ($env:PAY3FLOW_PUBLIC_APTOS_RPC_URL) { $env:PAY3FLOW_PUBLIC_APTOS_RPC_URL } else { "https://fullnode.mainnet.aptoslabs.com/v1" })
$tonApi     = $(if ($env:PAY3FLOW_PUBLIC_TON_API_URL) { $env:PAY3FLOW_PUBLIC_TON_API_URL } else { "https://tonapi.io" })
$tonManifest = $(if ($env:PAY3FLOW_PUBLIC_TONCONNECT_MANIFEST_URL) { $env:PAY3FLOW_PUBLIC_TONCONNECT_MANIFEST_URL } else { "$($cfg.PublicUrl)/tonconnect-manifest.json" })

$remoteScript = @"
set -euo pipefail
umask 077
namespace='$($cfg.Namespace)'
public_url='$($cfg.PublicUrl)'
image_tag='$ImageTag'
revision='$revisionFull'
solana_rpc='$solanaRpc'
sui_rpc='$suiRpc'
aptos_rpc='$aptosRpc'
ton_api='$tonApi'
ton_manifest='$tonManifest'

wait_ready() {
  curl --fail --silent --show-error --retry 20 --retry-delay 5 \
    --retry-max-time 180 --max-time 30 "`$public_url/health/ready" >/dev/null
}

kube() { k3s kubectl --request-timeout=30s -n "`$namespace" "`$@"; }

for service in swap users otc b2b frontend; do
  nerdctl --address /run/k3s/containerd/containerd.sock --namespace k8s.io image inspect "localhost/pay3flow/`$service:`$image_tag" >/dev/null
done

backup="/var/lib/pay3flow/backups/`$image_tag"
test ! -e "`$backup" || { echo "Backup already exists: `$backup" >&2; exit 1; }
install -d -m 700 "`$backup"
for service in swap users otc b2b frontend; do kube get deployment "pay3flow-`$service" -o json > "`$backup/`$service-before.json"; done
kube get configmap pay3flow-config -o json > "`$backup/config-before.json"

restore() {
  status=`$?
  if [[ "`$status" -ne 0 ]]; then
    echo "Rollout failed; restoring previous deployment specifications." >&2
    for service in swap users otc b2b frontend; do
      jq '{spec:.spec} | .spec.template.metadata.annotations["pay3flow.io/source-revision"] //= null' "`$backup/`$service-before.json" > "`$backup/`$service-rollback.json"
      kube patch deployment "pay3flow-`$service" --type=merge --patch-file "`$backup/`$service-rollback.json" || true
    done
    jq '{data:.data}' "`$backup/config-before.json" > "`$backup/config-rollback.json"
    kube patch configmap pay3flow-config --type=merge --patch-file "`$backup/config-rollback.json" || true
    for service in swap users otc b2b frontend; do kube rollout status "deployment/pay3flow-`$service" --timeout=5m || true; done
  fi
  exit "`$status"
}
trap restore EXIT

for service in swap users otc b2b frontend; do
  patch=`$(jq -n --arg service "`$service" --arg tag "`$image_tag" --arg revision "`$revision" --arg solana_rpc "`$solana_rpc" --arg sui_rpc "`$sui_rpc" --arg aptos_rpc "`$aptos_rpc" --arg ton_api "`$ton_api" --arg ton_manifest "`$ton_manifest" '(if `$service == "frontend" then "frontend" else "backend" end) as `$container | {spec:{template:{metadata:{annotations:{"pay3flow.io/source-revision":`$revision}},spec:{containers:[({name:`$container,image:("localhost/pay3flow/"+`$service+":"+`$tag),imagePullPolicy:"IfNotPresent"} + (if `$service == "frontend" then {env:[{name:"PUBLIC_SOLANA_RPC_URL",value:`$solana_rpc},{name:"PUBLIC_SUI_RPC_URL",value:`$sui_rpc},{name:"PUBLIC_APTOS_RPC_URL",value:`$aptos_rpc},{name:"PUBLIC_TON_API_URL",value:`$ton_api},{name:"PUBLIC_TONCONNECT_MANIFEST_URL",value:`$ton_manifest},{name:"PUBLIC_REOWN_PROJECT_ID",valueFrom:{secretKeyRef:{name:"pay3flow-secrets",key:"PUBLIC_REOWN_PROJECT_ID",optional:true}}}]} elif `$service == "users" then {env:[{name:"OTC_FEE_RECIPIENTS",valueFrom:{secretKeyRef:{name:"pay3flow-secrets",key:"OTC_FEE_RECIPIENTS",optional:true}}},{name:"OTC_INTENTS_VAULT",valueFrom:{secretKeyRef:{name:"pay3flow-secrets",key:"OTC_INTENTS_VAULT",optional:true}}},{name:"OTC_INTENTS_SWAP_VAULT",valueFrom:{secretKeyRef:{name:"pay3flow-secrets",key:"OTC_INTENTS_SWAP_VAULT",optional:true}}}]} elif `$service == "otc" then {env:[{name:"OTC_FEE_RECIPIENTS",valueFrom:{secretKeyRef:{name:"pay3flow-secrets",key:"OTC_FEE_RECIPIENTS"}}},{name:"OTC_INTENTS_VAULT",valueFrom:{secretKeyRef:{name:"pay3flow-secrets",key:"OTC_INTENTS_VAULT",optional:true}}},{name:"OTC_INTENTS_SWAP_VAULT",valueFrom:{secretKeyRef:{name:"pay3flow-secrets",key:"OTC_INTENTS_SWAP_VAULT",optional:true}}},{name:"OTC_VERIFIER_TOKEN",valueFrom:{secretKeyRef:{name:"pay3flow-secrets",key:"OTC_VERIFIER_TOKEN",optional:true}}},{name:"OTC_TREASURY_KEY_ETHEREUM","`$patch":"delete"},{name:"OTC_OBSERVER_FUNCTION_KEY","`$patch":"delete"},{name:"OTC_LEGACY_DRAIN","`$patch":"delete"},{name:"OTC_TREASURY_KEY_POLYGON_POS","`$patch":"delete"},{name:"OTC_TREASURY_KEY_AVALANCHE_C","`$patch":"delete"},{name:"OTC_TREASURY_KEY_TRON","`$patch":"delete"},{name:"OTC_TREASURY_KEY_APTOS","`$patch":"delete"},{name:"OTC_TREASURY_KEY_EVERSCALE","`$patch":"delete"},{name:"OTC_TREASURY_KEY_NEAR","`$patch":"delete"},{name:"OTC_TREASURY_KEY_SOLANA","`$patch":"delete"},{name:"OTC_TREASURY_KEY_TON","`$patch":"delete"},{name:"OTC_TON_API_KEY",valueFrom:{secretKeyRef:{name:"pay3flow-secrets",key:"OTC_TON_API_KEY",optional:true}}},{name:"OTC_TONCENTER_API_KEY",valueFrom:{secretKeyRef:{name:"pay3flow-secrets",key:"OTC_TONCENTER_API_KEY",optional:true}}}]} else {} end))]}}}}')
  kube patch deployment "pay3flow-`$service" --type=strategic -p "`$patch"
  kube rollout status "deployment/pay3flow-`$service" --timeout=8m
  wait_ready
done

patch=`$(jq -n --arg tag "`$image_tag" --arg revision "`$revision" '{data:{IMAGE_TAG:`$tag,SOURCE_REVISION:`$revision}}')
kube patch configmap pay3flow-config --type=merge -p "`$patch"
kube get deployments -o custom-columns=NAME:.metadata.name,READY:.status.readyReplicas,IMAGE:.spec.template.spec.containers[0].image
trap - EXIT
echo "Rollback snapshot: `$backup"
"@

$remoteScript | Invoke-Remote -Config $cfg -Bash | Out-Null
if ($LASTEXITCODE -ne 0) {
    # The remote script already restored the previous deployments.
    throw "Remote rollout failed (exit $LASTEXITCODE). Previous deployments were restored on the host; see output above."
}

Write-Step "Verifying public endpoints"
Test-PublicVerify -PublicUrl $cfg.PublicUrl

Write-Step "Deploy complete: $ImageTag ($revisionShort)"
Write-Host "Rollback with: .\deploy\powershell\rollback.ps1 -ImageTag $ImageTag"
