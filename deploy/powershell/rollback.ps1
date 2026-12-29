#Requires -Version 5.1
<#
.SYNOPSIS
    Roll back to a previous deploy snapshot (PowerShell port of `nix run .#rollback`).
.DESCRIPTION
    Restores all application deployments and the ConfigMap from
    /var/lib/pay3flow/backups/<ImageTag>.
.EXAMPLE
    .\deploy\powershell\rollback.ps1 -ImageTag live-20261209-abc1234
#>
[CmdletBinding()]
param(
    [Parameter(Mandatory = $true)][string]$ImageTag
)
$ErrorActionPreference = "Stop"
Set-StrictMode -Version Latest
Import-Module (Join-Path $PSScriptRoot "Pay3Flow.Deploy.psm1") -Force

if ($ImageTag -notmatch "^[A-Za-z0-9_][A-Za-z0-9_.-]{0,127}$") {
    throw "Invalid image tag: $ImageTag"
}

$cfg = Get-DeployConfig
Write-Step "Rolling back to snapshot $ImageTag on $($cfg.User)@$($cfg.Host)"

$remoteScript = @"
set -euo pipefail
namespace='$($cfg.Namespace)'
image_tag='$ImageTag'
kube() { k3s kubectl --request-timeout=30s -n "`$namespace" "`$@"; }
backup="/var/lib/pay3flow/backups/`$image_tag"
for service in swap users otc b2b frontend; do test -s "`$backup/`$service-before.json"; done
for service in swap users otc b2b frontend; do
  jq '{spec:.spec} | .spec.template.metadata.annotations["pay3flow.io/source-revision"] //= null' "`$backup/`$service-before.json" > "`$backup/`$service-rollback.json"
  kube patch deployment "pay3flow-`$service" --type=merge --patch-file "`$backup/`$service-rollback.json"
done
if test -s "`$backup/config-before.json"; then
  jq '{data:.data}' "`$backup/config-before.json" > "`$backup/config-rollback.json"
  kube patch configmap pay3flow-config --type=merge --patch-file "`$backup/config-rollback.json"
fi
for service in swap users otc b2b frontend; do kube rollout status "deployment/pay3flow-`$service" --timeout=5m; done
"@

$remoteScript | Invoke-Remote -Config $cfg -Bash | Out-Null
if ($LASTEXITCODE -ne 0) { throw "Rollback failed (exit $LASTEXITCODE)." }

Write-Step "Verifying rolled-back production"
Test-PublicVerify -PublicUrl $cfg.PublicUrl
Write-Step "Rollback to $ImageTag complete."
