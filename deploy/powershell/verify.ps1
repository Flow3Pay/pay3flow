#Requires -Version 5.1
<#
.SYNOPSIS
    Public production check (PowerShell port of `nix run .#verify`).
.EXAMPLE
    .\deploy\powershell\verify.ps1
#>
[CmdletBinding()]
param()
$ErrorActionPreference = "Stop"
Set-StrictMode -Version Latest
Import-Module (Join-Path $PSScriptRoot "Pay3Flow.Deploy.psm1") -Force

$cfg = Get-DeployConfig
Test-PublicVerify -PublicUrl $cfg.PublicUrl

Write-Step "Inspecting deployments on $($cfg.Host)"
Invoke-RemoteChecked -Config $cfg -Arguments @(
    "k3s kubectl --request-timeout=30s -n '$($cfg.Namespace)' get deployments -o custom-columns=NAME:.metadata.name,READY:.status.readyReplicas,IMAGE:.spec.template.spec.containers[0].image"
)
