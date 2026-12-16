#Requires -Version 5.1
<#
.SYNOPSIS
    Tightens the ACL on the deploy SSH key to the current Windows user only.
.DESCRIPTION
    OpenSSH on Windows refuses private keys readable by other users. Run this
    if the deploy scripts report the key is too open, or after copying a new
    key into deploy\powershell\ssh\lefine_pro.
.EXAMPLE
    .\deploy\powershell\fix-key-acl.ps1
#>
[CmdletBinding()]
param(
    [string]$KeyFile
)
$ErrorActionPreference = "Stop"
Set-StrictMode -Version Latest
Import-Module (Join-Path $PSScriptRoot "Pay3Flow.Deploy.psm1") -Force

if (-not $KeyFile) {
    $KeyFile = Join-Path $PSScriptRoot "ssh\lefine_pro"
}
Protect-DeployKey -KeyFile $KeyFile
Write-Host "ACL tightened on $KeyFile"
& icacls $KeyFile
