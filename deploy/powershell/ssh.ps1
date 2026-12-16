#Requires -Version 5.1
<#
.SYNOPSIS
    Opens an interactive SSH shell on the production host with the deploy key.
.EXAMPLE
    .\deploy\powershell\ssh.ps1
#>
[CmdletBinding()]
param()
$ErrorActionPreference = "Stop"
Set-StrictMode -Version Latest
Import-Module (Join-Path $PSScriptRoot "Pay3Flow.Deploy.psm1") -Force

$cfg = Get-DeployConfig
$code = Invoke-Remote -Config $cfg -Interactive
exit $code
