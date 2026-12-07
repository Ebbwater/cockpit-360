<#
.SYNOPSIS
Fixture proof for resolve-signtool.ps1 and the windows-build.yml workflow contract.
#>
[CmdletBinding()]
param()

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

$Here = Split-Path -Parent ($PSCmdlet.MyInvocation.MyCommand.Path ?? $MyInvocation.MyCommand.Path)
$Resolver = Join-Path $Here 'resolve-signtool.ps1'
if (-not (Test-Path -LiteralPath $Resolver -PathType Leaf)) {
    Write-Host "error: resolver not found at $Resolver"
    exit 2
}

$script:Passed = 0
$script:Failed = 0
function Pass { param([string]$Name) $script:Passed++; Write-Host "PASS  $Name" }
function Fail { param([string]$Name, [string]$Detail) $script:Failed++; Write-Host "FAIL  $Name`n        $Detail" }

function New-PeImage {
    param([string]$Path, [int]$Machine)
    $bytes = New-Object byte[] 0x200
    $bytes[0] = 0x4D; $bytes[1] = 0x5A
    $lfanew = 0x80
    [System.BitConverter]::GetBytes([int]$lfanew).CopyTo($bytes, 0x3C)
    $bytes[$lfanew] = 0x50; $bytes[$lfanew + 1] = 0x45
    [System.BitConverter]::GetBytes([int]$Machine).CopyTo($bytes, $lfanew + 4)
    $dir = Split-Path -Parent $Path
    if (-not (Test-Path -LiteralPath $dir)) { New-Item -ItemType Directory -Path $dir -Force | Out-Null }
    [System.IO.File]::WriteAllBytes($Path, $bytes)
}

function New-SdkVersion {
    param([string]$KitsRoot, [string]$Version, [int]$Machine = 0x8664, [switch]$NoExe)
    $dir = Join-Path (Join-Path $KitsRoot 'bin') (Join-Path $Version 'x64')
    New-Item -ItemType Directory -Path $dir -Force | Out-Null
    if (-not $NoExe) { New-PeImage -Path (Join-Path $dir 'signtool.exe') -Machine $Machine }
    return $dir
}

function Invoke-Resolver {
    param([string]$KitsRoot)
    $info = New-Object 'System.Collections.Generic.List[string]'
    $err = $null
    $result = $null
    try {
        $result = & $Resolver -KitsRoot $KitsRoot -InformationVariable infoVar 6>&1 |
            ForEach-Object {
                if ($_ -is [System.Management.Automation.InformationRecord]) {
                    $info.Add($_.MessageData.ToString())
                } else { $_ }
            }
    } catch { $err = $_.Exception.Message }
    $success = @()
    if ($null -ne $result) {
        foreach ($item in @($result)) {
            if ($item -is [System.Management.Automation.InformationRecord]) { $info.Add($item.MessageData.ToString()) }
            else { $success += $item }
        }
    }
    return [pscustomobject]@{ Success = $success; Info = ($info -join "`n"); Error = $err }
}

$Root = Join-Path ([System.IO.Path]::GetTempPath()) ("cockpit-signtool-" + [guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory -Path $Root -Force | Out-Null
try {
    $t1 = Join-Path $Root 'r1'
    New-SdkVersion -KitsRoot $t1 -Version '10.0.9.0' | Out-Null
    $w1 = New-SdkVersion -KitsRoot $t1 -Version '10.0.10.0'
    $r = Invoke-Resolver -KitsRoot $t1
    if ($r.Success.Count -eq 1 -and $r.Success[0] -eq (Join-Path $w1 'signtool.exe')) { Pass 'R1 numeric ordering' } else { Fail 'R1' $r.Error }

    $t3 = Join-Path $Root 'r3'
    New-SdkVersion -KitsRoot $t3 -Version '10.0.26100.0' -Machine 0x014c | Out-Null
    $w3 = New-SdkVersion -KitsRoot $t3 -Version '10.0.22621.0' -Machine 0x8664
    $r = Invoke-Resolver -KitsRoot $t3
    if ($r.Success.Count -eq 1 -and $r.Success[0] -eq (Join-Path $w3 'signtool.exe')) { Pass 'R3 x86 rejected, older x64 selected' } else { Fail 'R3' $r.Error }

    $t5 = Join-Path $Root 'r5'
    $alias = Join-Path (Join-Path $t5 'bin') 'x64'
    New-PeImage -Path (Join-Path $alias 'signtool.exe') -Machine 0x8664
    $r = Invoke-Resolver -KitsRoot $t5
    if ($r.Success.Count -eq 1 -and $r.Success[0] -eq (Join-Path $alias 'signtool.exe')) { Pass 'R5 unversioned fallback' } else { Fail 'R5' $r.Error }

    $Workflow = Join-Path (Split-Path -Parent (Split-Path -Parent (Split-Path -Parent $Here))) '.github/workflows/windows-build.yml'
    if (Test-Path -LiteralPath $Workflow -PathType Leaf) {
        $text = Get-Content -Raw -LiteralPath $Workflow
        if ($text -match '\$signtool = & \./deploy/windows/msix/resolve-signtool\.ps1' -and $text -match 'parse-wack-report\.ps1') {
            Pass 'W1/W3 workflow resolver & report parser present'
        } else {
            Fail 'W1/W3' 'workflow missing resolver or report parser invocation'
        }
    }
} finally {
    Remove-Item -LiteralPath $Root -Recurse -Force -ErrorAction SilentlyContinue
}

Write-Host "== $($script:Passed) passed, $($script:Failed) failed"
if ($script:Failed -gt 0) { exit 1 }
