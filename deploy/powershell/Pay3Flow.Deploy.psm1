#Requires -Version 5.1
<#
.SYNOPSIS
    PowerShell deployment tooling for Pay3Flow production (Windows).

.DESCRIPTION
    Shared helpers used by deploy.ps1 and the scripts in this folder.
    Mirrors the Nix production flow in deploy/release.nix without requiring
    Nix, bash or jq on the workstation:
      * archive the selected commit with `git archive`
      * build backend/frontend images on the host with nerdctl/buildctl
      * snapshot current deployments + ConfigMap for rollback
      * patch both deployments, wait for rollout and readiness
      * verify the public URLs; on failure restore the snapshot

    The private deploy key lives in .\ssh\lefine_pro (git-ignored). ACLs on
    the key are tightened to the current user; rerun Protect-DeployKey if
    Windows keeps complaining.
#>
Set-StrictMode -Version Latest

$script:RepoRoot = (Resolve-Path (Join-Path $PSScriptRoot "..\..")).Path

function Get-DeployConfig {
    [CmdletBinding()]
    param()

    $namespace = $env:PAY3FLOW_NAMESPACE
    if (-not $namespace) { $namespace = "pay3flow" }
    $publicUrl = $env:PAY3FLOW_PUBLIC_URL
    if (-not $publicUrl) { $publicUrl = "https://pay3flow.lefine.pro" }

    $keyFile = $env:PAY3FLOW_DEPLOY_IDENTITY_FILE
    if (-not $keyFile) {
        $keyFile = Join-Path $PSScriptRoot "ssh\lefine_pro"
    }
    if (-not [System.IO.Path]::IsPathRooted($keyFile)) {
        $keyFile = Join-Path $script:RepoRoot $keyFile
    }

    [pscustomobject]@{
        Host      = $(if ($env:PAY3FLOW_DEPLOY_HOST) { $env:PAY3FLOW_DEPLOY_HOST } else { "195.123.218.200" })
        User      = $(if ($env:PAY3FLOW_DEPLOY_USER) { $env:PAY3FLOW_DEPLOY_USER } else { "root" })
        Namespace = $namespace
        PublicUrl = $publicUrl.TrimEnd("/")
        KeyFile   = $keyFile
        RepoRoot  = $script:RepoRoot
    }
}

function Test-DeployKey {
    [CmdletBinding()]
    param(
        [Parameter(Mandatory = $true)][string]$KeyFile
    )
    if (-not (Test-Path -LiteralPath $KeyFile)) {
        throw "Deploy key not found: $KeyFile`nCopy your private key there (see deploy\powershell\README.md) and rerun."
    }
    # Windows OpenSSH rejects CRLF keys with "invalid format"; normalize to LF.
    $content = [IO.File]::ReadAllText($KeyFile)
    if ($content.Contains("`r`n")) {
        $lf = ($content -replace "`r`n", "`n").TrimEnd("`n") + "`n"
        $tmp = "$KeyFile.normalize.tmp"
        [IO.File]::WriteAllText($tmp, $lf, (New-Object Text.UTF8Encoding $false))
        # The read-only ACL (single user, R) blocks overwrite; grant write,
        # copy over, then re-tighten.
        $identity0 = [System.Security.Principal.WindowsIdentity]::GetCurrent().Name
        & icacls $tmp /inheritance:r /grant:r "${identity0}:R" | Out-Null
        & icacls $KeyFile /grant:r "${identity0}:F" | Out-Null
        Copy-Item -LiteralPath $tmp -Destination $KeyFile -Force
        & icacls $KeyFile /inheritance:r /grant:r "${identity0}:R" | Out-Null
        & icacls $tmp /grant:r "${identity0}:F" | Out-Null
        Remove-Item -LiteralPath $tmp -Force -ErrorAction SilentlyContinue
        Write-Host "Normalized deploy key line endings to LF."
    }
    $acl = & icacls $KeyFile 2>$null | Out-String
    if ($acl -match "Everyone|BUILTIN\\Users|NT AUTHORITY\\Authenticated Users") {
        Write-Warning "Key ACL looks too open, tightening it..."
        Protect-DeployKey -KeyFile $KeyFile
    }
}

function Protect-DeployKey {
    [CmdletBinding()]
    param(
        [Parameter(Mandatory = $true)][string]$KeyFile
    )
    $identity = [System.Security.Principal.WindowsIdentity]::GetCurrent().Name
    & icacls $KeyFile /inheritance:r /grant:r "${identity}:R" | Out-Null
    if ($LASTEXITCODE -ne 0) { throw "icacls failed while tightening key ACL (exit $LASTEXITCODE)." }
}

function Invoke-Remote {
    <#
    .SYNOPSIS
        Runs a command on the production host over SSH with the deploy key.
    .DESCRIPTION
        Argument mode (no -ScriptBlock text crossing quoting boundaries):
        Invoke-Remote -Config $cfg -Arguments @("hostname")
        Script mode (pipe a here-string into stdin on the remote):
        "...script..." | Invoke-Remote -Config $cfg -Bash
    #>
    [CmdletBinding()]
    param(
        [Parameter(Mandatory = $true)]$Config,
        [Parameter(ValueFromPipeline = $true)][string[]]$Script,
        [string[]]$Arguments,
        [switch]$Bash,
        [switch]$Interactive
    )
    begin {
        Test-DeployKey -KeyFile $Config.KeyFile
        $ssh = "$env:WINDIR\System32\OpenSSH\ssh.exe"
        if (-not (Test-Path -LiteralPath $ssh)) { $ssh = "ssh" }
        $target = "$($Config.User)@$($Config.Host)"
        $sshArgs = @("-i", $Config.KeyFile, "-o", "BatchMode=yes", "-o", "ConnectTimeout=15",
            "-o", "StrictHostKeyChecking=accept-new", $target)
    }
    process {
        if ($Interactive) {
            & $ssh @sshArgs
            return [int]$LASTEXITCODE
        }
        # Route child output to the host instead of the success stream so the
        # function returns only the exit code. Otherwise callers that capture
        # the result get an array of stdout lines plus the int, and `-ne 0`
        # tests the array (truthy whenever the remote command printed).
        # The script is piped into ssh so it reaches the remote `bash -s`
        # stdin; without this the native command reads the console and hangs.
        if ($Bash) {
            $text = ($Script -join "`n")
            $text | & $ssh @sshArgs "tr -d '\r' | bash -s" | ForEach-Object { Write-Host $_ }
            return [int]$LASTEXITCODE
        }
        & $ssh @sshArgs @Arguments | ForEach-Object { Write-Host $_ }
        return [int]$LASTEXITCODE
    }
}

function Invoke-RemoteChecked {
    [CmdletBinding()]
    param(
        [Parameter(Mandatory = $true)]$Config,
        [Parameter(Mandatory = $true)][string[]]$Arguments
    )
    $code = Invoke-Remote -Config $Config -Arguments $Arguments
    if ($code -ne 0) { throw "Remote command failed (exit $code): $($Arguments -join ' ')" }
}

function Send-ReleaseArchive {
    <#
    .SYNOPSIS
        Streams `git archive <revision>` into a remote directory without
        writing a tarball to local disk: git archive | ssh "tar -xf - -C dir".
    #>
    [CmdletBinding()]
    param(
        [Parameter(Mandatory = $true)]$Config,
        [Parameter(Mandatory = $true)][string]$Revision,
        [Parameter(Mandatory = $true)][string]$RemoteDir
    )
    Test-DeployKey -KeyFile $Config.KeyFile
    Invoke-RemoteChecked -Config $Config -Arguments @("mkdir -p '$RemoteDir'")
    $git = (Get-Command git.exe -ErrorAction Stop).Source
    $ssh = "$env:WINDIR\System32\OpenSSH\ssh.exe"
    if (-not (Test-Path -LiteralPath $ssh)) { $ssh = "ssh" }
    $target = "$($Config.User)@$($Config.Host)"

    # Two processes, one pipe in PowerShell: start ssh with stdin redirected
    # from a pipe fed by git's stdout.
    $psi = New-Object System.Diagnostics.ProcessStartInfo
    $psi.FileName = $ssh
    $psi.Arguments = "-i `"$($Config.KeyFile)`" -o BatchMode=yes -o ConnectTimeout=15 -o StrictHostKeyChecking=accept-new $target `"tar -xf - -C '$RemoteDir'`""
    $psi.UseShellExecute = $false
    $psi.RedirectStandardInput = $true
    $sshProc = [System.Diagnostics.Process]::Start($psi)
    try {
        $gitPsi = New-Object System.Diagnostics.ProcessStartInfo
        $gitPsi.FileName = $git
        $gitPsi.Arguments = "-C `"$($Config.RepoRoot)`" archive $Revision"
        $gitPsi.UseShellExecute = $false
        $gitPsi.RedirectStandardOutput = $true
        $gitProc = [System.Diagnostics.Process]::Start($gitPsi)
        $buf = New-Object byte[] 65536
        while ($true) {
            $read = $gitProc.StandardOutput.BaseStream.Read($buf, 0, $buf.Length)
            if ($read -le 0) { break }
            $sshProc.StandardInput.BaseStream.Write($buf, 0, $read)
        }
        $gitProc.WaitForExit()
        if ($gitProc.ExitCode -ne 0) { throw "git archive failed (exit $($gitProc.ExitCode))." }
    }
    finally {
        try { $sshProc.StandardInput.Close() } catch { }
        $sshProc.WaitForExit()
    }
    if ($sshProc.ExitCode -ne 0) { throw "Remote untar failed (exit $($sshProc.ExitCode))." }
}

function Wait-HttpReady {
    [CmdletBinding()]
    param(
        [Parameter(Mandatory = $true)][string]$PublicUrl,
        [int]$TimeoutSeconds = 180
    )
    $url = "$PublicUrl/health/ready"
    $deadline = (Get-Date).AddSeconds($TimeoutSeconds)
    $lastError = $null
    while ((Get-Date) -lt $deadline) {
        try {
            $resp = Invoke-WebRequest -Uri $url -UseBasicParsing -TimeoutSec 30 -ErrorAction Stop
            if ($resp.StatusCode -ge 200 -and $resp.StatusCode -lt 300) { return }
        }
        catch { $lastError = $_.Exception.Message }
        Start-Sleep -Seconds 5
    }
    throw "Public readiness never became OK at $url within ${TimeoutSeconds}s. Last error: $lastError"
}

function Test-PublicVerify {
    [CmdletBinding()]
    param(
        [Parameter(Mandatory = $true)][string]$PublicUrl
    )
    Wait-HttpReady -PublicUrl $PublicUrl
    foreach ($currency in @("RUB", "AMD", "BYN", "UAH", "KZT")) {
        $rates = Invoke-RestMethod -Uri "$PublicUrl/api/reference-rates?from=USD&to=$currency&market=noncash" -TimeoutSec 30
        if (-not $rates.rates -or @($rates.rates).Count -eq 0) {
            throw "No USD->$currency reference rates at $PublicUrl."
        }
    }
    $pair = Invoke-RestMethod -Uri "$PublicUrl/api/reference-rates?from=RUB&to=AMD&market=noncash" -TimeoutSec 30
    $rateCount = @($pair.rates).Count
    $unavailable = if ($null -eq $pair.unavailable_sources) { 0 } else { @($pair.unavailable_sources).Count }
    if ($rateCount -ne 2 -or $unavailable -ne 0) {
        throw "RUB->AMD benchmark incomplete at $PublicUrl (rates=$rateCount unavailable=$unavailable)."
    }
    $home = Invoke-WebRequest -Uri "$PublicUrl/" -UseBasicParsing -TimeoutSec 30
    if ($home.StatusCode -ne 200) { throw "Frontend home returned HTTP $($home.StatusCode)." }
    Write-Host "Verified $PublicUrl : readiness, fiat benchmarks and frontend"
}

function Write-Step {
    [CmdletBinding()]
    param([Parameter(Mandatory = $true)][string]$Message)
    $stamp = Get-Date -Format "HH:mm:ss"
    Write-Host "[$stamp] $Message" -ForegroundColor Cyan
}
