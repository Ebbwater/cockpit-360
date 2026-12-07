<#
.SYNOPSIS
Resolve the x64 SignTool that ships with an installed Windows SDK.

.DESCRIPTION
The Windows SDK installs SignTool under a version-stamped bin directory,
`%ProgramFiles(x86)%\Windows Kits\10\bin\<sdk-version>\x64\signtool.exe`. The
unversioned `bin\x64` alias is not guaranteed on newer hosted runners.

This script walks versioned SDK directories newest-first (numeric per dotted
component), accepts only a readable PE image whose COFF machine field is AMD64
(`0x8664`), falls back to `bin\x64\signtool.exe` last, and throws a terminating
error naming every candidate rejected when none qualify.

The success stream carries one line: the absolute path of the chosen exe.
Diagnostic lines go to the information stream (`Write-Host`), so `$signtool = &
./deploy/windows/msix/resolve-signtool.ps1` captures a single string.

.PARAMETER KitsRoot
Windows Kits 10 root. Defaults to `%ProgramFiles(x86)%\Windows Kits\10`.
#>
[CmdletBinding()]
param(
    [string]$KitsRoot
)

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

$Amd64 = 0x8664
$NonX64Machines = @{
    0x014c = 'x86 (i386)'
    0x01c0 = 'ARM'
    0x01c4 = 'ARM (Thumb-2)'
    0x0200 = 'Itanium'
    0xaa64 = 'ARM64'
}

$Audit = New-Object 'System.Collections.Generic.List[string]'

function Get-PeMachine {
    param([Parameter(Mandatory = $true)][string]$Path)
    try {
        $fs = [System.IO.File]::Open(
            $Path,
            [System.IO.FileMode]::Open,
            [System.IO.FileAccess]::Read,
            [System.IO.FileShare]::ReadWrite)
    } catch {
        return $null
    }
    try {
        if ($fs.Length -lt 0x40) { return $null }
        $br = New-Object System.IO.BinaryReader($fs)
        if ($br.ReadUInt16() -ne 0x5A4D) { return $null }
        [void]$fs.Seek(0x3C, [System.IO.SeekOrigin]::Begin)
        $lfanew = $br.ReadInt32()
        if ($lfanew -lt 0x40 -or ($lfanew + 6) -gt $fs.Length) { return $null }
        [void]$fs.Seek($lfanew, [System.IO.SeekOrigin]::Begin)
        if ($br.ReadUInt32() -ne 0x00004550) { return $null }
        return [int]$br.ReadUInt16()
    } catch {
        return $null
    } finally {
        $fs.Dispose()
    }
}

if ([string]::IsNullOrWhiteSpace($KitsRoot)) {
    $pf86 = ${env:ProgramFiles(x86)}
    if ([string]::IsNullOrWhiteSpace($pf86)) {
        throw ('Cannot resolve SignTool: ProgramFiles(x86) is not set, so the Windows Kits root is unknown. ' +
            'Pass -KitsRoot with the SDK root (normally <ProgramFiles(x86)>\Windows Kits\10).')
    }
    $KitsRoot = Join-Path (Join-Path $pf86 'Windows Kits') '10'
}

if (-not (Test-Path -LiteralPath $KitsRoot -PathType Container)) {
    throw ("Cannot resolve SignTool: the Windows Kits root '$KitsRoot' does not exist or is not a directory.")
}

$BinRoot = Join-Path $KitsRoot 'bin'
if (-not (Test-Path -LiteralPath $BinRoot -PathType Container)) {
    throw ("Cannot resolve SignTool: no 'bin' directory under the Windows Kits root '$KitsRoot'.")
}

$VersionPattern = '^\d{1,10}(\.\d{1,10}){3}$'
$Versioned = New-Object 'System.Collections.Generic.List[object]'
foreach ($dir in @(Get-ChildItem -LiteralPath $BinRoot -Directory -Force)) {
    if ($dir.Name -notmatch $VersionPattern) { continue }
    $parts = $dir.Name.Split('.')
    $sortKey = ($parts | ForEach-Object { $_.PadLeft(10, '0') }) -join '.'
    $Versioned.Add([pscustomobject]@{
            Name    = $dir.Name
            Path    = $dir.FullName
            SortKey = $sortKey
        })
}

$Ordered = New-Object 'System.Collections.Generic.List[object]'
$sorted = @($Versioned | Sort-Object -Property `
        @{ Expression = { $_.SortKey }; Descending = $true },
        @{ Expression = { $_.Name }; Descending = $false })
foreach ($v in $sorted) {
    $Ordered.Add([pscustomobject]@{
            Label = "SDK $($v.Name)"
            Exe   = Join-Path (Join-Path $v.Path 'x64') 'signtool.exe'
        })
}
$Ordered.Add([pscustomobject]@{
        Label = 'unversioned bin\x64'
        Exe   = Join-Path (Join-Path $BinRoot 'x64') 'signtool.exe'
    })

$Selected = $null
$SelectedLabel = $null

foreach ($candidate in $Ordered) {
    $path = $candidate.Exe
    if (-not (Test-Path -LiteralPath $path -PathType Leaf)) {
        $line = "reject  {0,-22} {1}  (no such file)" -f $candidate.Label, $path
        $Audit.Add($line); Write-Host $line
        continue
    }

    $machine = Get-PeMachine -Path $path
    if ($null -eq $machine) {
        $line = "reject  {0,-22} {1}  (not a readable PE image)" -f $candidate.Label, $path
        $Audit.Add($line); Write-Host $line
        continue
    }

    if ($machine -ne $Amd64) {
        $what = if ($NonX64Machines.ContainsKey($machine)) {
            $NonX64Machines[$machine]
        } else {
            'unrecognised machine'
        }
        $line = "reject  {0,-22} {1}  (PE machine 0x{2:x4}: {3}, not x64)" -f $candidate.Label, $path, $machine, $what
        $Audit.Add($line); Write-Host $line
        continue
    }

    $line = "accept  {0,-22} {1}  (PE machine 0x{2:x4}: x64)" -f $candidate.Label, $path, $machine
    $Audit.Add($line); Write-Host $line
    $Selected = $path
    $SelectedLabel = $candidate.Label
    break
}

if ($null -eq $Selected) {
    $examined = ($Ordered | ForEach-Object { '  - ' + $_.Exe }) -join [Environment]::NewLine
    $rejected = ($Audit | ForEach-Object { '  ' + $_ }) -join [Environment]::NewLine
    throw ("Cannot resolve SignTool: no supported signtool.exe exists under '$KitsRoot'." + [Environment]::NewLine +
        'Examined, in order:' + [Environment]::NewLine + $examined + [Environment]::NewLine +
        'Rejections:' + [Environment]::NewLine + $rejected + [Environment]::NewLine +
        'Install the Windows SDK (its Windows App Certification Kit carries SignTool) or pass -KitsRoot with the SDK root.')
}

Write-Host ("signtool: {0}  [{1}]" -f $Selected, $SelectedLabel)
Write-Output $Selected
