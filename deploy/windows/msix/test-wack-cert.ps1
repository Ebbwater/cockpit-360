<#
.SYNOPSIS
Fixture proof for wack-cert.ps1 and workflow certificate selection.
#>
[CmdletBinding()]
param([string]$WorkflowPath)

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

$Here = Split-Path -Parent ($PSCmdlet.MyInvocation.MyCommand.Path ?? $MyInvocation.MyCommand.Path)
$CertScript = Join-Path $Here 'wack-cert.ps1'
. $CertScript

if ([string]::IsNullOrWhiteSpace($WorkflowPath)) {
    $WorkflowPath = Join-Path (Split-Path -Parent (Split-Path -Parent (Split-Path -Parent $Here))) '.github/workflows/windows-build.yml'
}

$script:Passed = 0
$script:Failed = 0
function Pass { param([string]$Name) $script:Passed++; Write-Host "PASS  $Name" }
function Fail { param([string]$Name, [string]$Detail) $script:Failed++; Write-Host "FAIL  $Name`n        $Detail" }

$Publisher = 'CN=32700780-5AAE-4D15-A591-B49543B86C16'
$CodeSigning = '1.3.6.1.5.5.7.3.3'

function New-TestCert {
    param([string]$Subject = $Publisher, [switch]$NoEku, [switch]$WithoutKey)
    $rsa = [System.Security.Cryptography.RSA]::Create(2048)
    $req = New-Object System.Security.Cryptography.X509Certificates.CertificateRequest(
        $Subject, $rsa,
        [System.Security.Cryptography.HashAlgorithmName]::SHA256,
        [System.Security.Cryptography.RSASignaturePadding]::Pkcs1)
    if (-not $NoEku) {
        $oids = New-Object System.Security.Cryptography.OidCollection
        [void]$oids.Add((New-Object System.Security.Cryptography.Oid($CodeSigning)))
        $req.CertificateExtensions.Add(
            (New-Object System.Security.Cryptography.X509Certificates.X509EnhancedKeyUsageExtension($oids, $false)))
    }
    $cert = $req.CreateSelfSigned((Get-Date).AddMinutes(-5), (Get-Date).AddDays(1))
    if ($WithoutKey) {
        return [System.Security.Cryptography.X509Certificates.X509Certificate2]::new([byte[]]$cert.RawData)
    }
    return $cert
}

$good = New-TestCert
$r1 = Test-WackSigningCertificate -Certificate $good -ExpectedSubject $Publisher
if ($r1.Ok) { Pass 'C1a valid cert accepted' } else { Fail 'C1a' ($r1.Reasons -join '; ') }

$r2 = Test-WackSigningCertificate -Certificate (New-TestCert -WithoutKey) -ExpectedSubject $Publisher
if (-not $r2.Ok) { Pass 'C1b missing private key rejected' } else { Fail 'C1b' 'expected rejection' }

$r3 = Test-WackSigningCertificate -Certificate (New-TestCert -NoEku) -ExpectedSubject $Publisher
if (-not $r3.Ok) { Pass 'C1c missing EKU rejected' } else { Fail 'C1c' 'expected rejection' }

$r4 = Test-WackSigningCertificate -Certificate (New-TestCert -Subject 'CN=other') -ExpectedSubject $Publisher
if (-not $r4.Ok) { Pass 'C1d mismatched subject rejected' } else { Fail 'C1d' 'expected rejection' }

if (Test-Path -LiteralPath $WorkflowPath -PathType Leaf) {
    $text = Get-Content -Raw -LiteralPath $WorkflowPath
    if ($text -match '/sha1\s+\$certThumbprint' -and $text -notmatch '/n\s+\$env:MSIX_PUBLISHER') {
        Pass 'C3 workflow signs by /sha1 thumbprint'
    } else {
        Fail 'C3' 'workflow missing /sha1 selection or still uses /n'
    }
}

Write-Host "== $($script:Passed) passed, $($script:Failed) failed"
if ($script:Failed -gt 0) { exit 1 }
