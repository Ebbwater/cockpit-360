<#
.SYNOPSIS
Validate the throwaway certificate the WACK gate signs with.

.DESCRIPTION
SignTool `/n` matches against CERT_SIMPLE_NAME_STR (which strips `CN=`), so
selecting by subject name against `CN=<GUID>` can fail with zero matching
certificates. The WACK gate selects the ephemeral certificate by `/sha1`
thumbprint instead, and verifies via this file that the certificate in
`Cert:\CurrentUser\My` has a private key, the Code Signing EKU
(`1.3.6.1.5.5.7.3.3`), a valid time window, DigitalSignature key usage when
present, and an ordinal match against the manifest Publisher DN.
#>

function Test-WackSigningCertificate {
    [CmdletBinding()]
    param(
        [Parameter(Mandatory = $true)][System.Security.Cryptography.X509Certificates.X509Certificate2]$Certificate,
        [Parameter(Mandatory = $true)][string]$ExpectedSubject,
        [string]$CodeSigningOid = '1.3.6.1.5.5.7.3.3',
        [datetime]$Now = (Get-Date)
    )

    $reasons = New-Object 'System.Collections.Generic.List[string]'

    if (-not $Certificate.HasPrivateKey) {
        $reasons.Add('the certificate has no private key in this store')
    }

    $ekuExt = @($Certificate.Extensions | Where-Object { $_.Oid.Value -eq '2.5.29.37' })
    if ($ekuExt.Count -eq 0) {
        $reasons.Add("no Enhanced Key Usage extension, so the Code Signing EKU ($CodeSigningOid) is absent")
    } else {
        $oids = @()
        try {
            $oids = @($ekuExt[0].EnhancedKeyUsages | ForEach-Object { $_.Value })
        } catch {
            $oids = @()
        }
        if ($oids -notcontains $CodeSigningOid) {
            $reasons.Add(("Enhanced Key Usage does not contain the Code Signing EKU {0} (has: {1})" -f
                    $CodeSigningOid, (($oids -join ', '))))
        }
    }

    if ($Now -lt $Certificate.NotBefore) {
        $reasons.Add(("the certificate is not valid yet (NotBefore {0:o})" -f $Certificate.NotBefore))
    }
    if ($Now -gt $Certificate.NotAfter) {
        $reasons.Add(("the certificate has expired (NotAfter {0:o})" -f $Certificate.NotAfter))
    }

    $kuExt = @($Certificate.Extensions | Where-Object { $_.Oid.Value -eq '2.5.29.15' })
    if ($kuExt.Count -gt 0) {
        try {
            $ku = [System.Security.Cryptography.X509Certificates.X509KeyUsageExtension]$kuExt[0]
            if (-not ($ku.KeyUsages -band [System.Security.Cryptography.X509Certificates.X509KeyUsageFlags]::DigitalSignature)) {
                $reasons.Add(("the Key Usage extension does not allow DigitalSignature (has: {0})" -f $ku.KeyUsages))
            }
        } catch {
            $reasons.Add('the Key Usage extension could not be decoded')
        }
    }

    if (-not [string]::Equals($Certificate.Subject, $ExpectedSubject, [System.StringComparison]::Ordinal)) {
        $reasons.Add(("the subject '{0}' is not exactly the manifest Publisher '{1}'" -f
                $Certificate.Subject, $ExpectedSubject))
    }

    [pscustomobject]@{
        Ok         = ($reasons.Count -eq 0)
        Reasons    = @($reasons)
        Subject    = $Certificate.Subject
        Thumbprint = $Certificate.Thumbprint
    }
}

function Get-WackSigningCertThumbprint {
    [CmdletBinding()]
    param(
        [Parameter(Mandatory = $true)][string]$Thumbprint,
        [Parameter(Mandatory = $true)][string]$ExpectedSubject,
        [string]$StorePath = 'Cert:\CurrentUser\My'
    )

    $normalised = ($Thumbprint -replace '\s', '').ToUpperInvariant()
    if ($normalised -notmatch '^[0-9A-F]{40}$') {
        throw "Not a SHA-1 certificate thumbprint (40 hex digits): '$Thumbprint'"
    }

    $certPath = Join-Path $StorePath $normalised
    if (-not (Test-Path -LiteralPath $certPath)) {
        throw (("The certificate {0} is not in {1}, so SignTool's /sha1 selection would find nothing there. " +
                'The certificate must be created in, or imported to, the same store the sign step opens.') -f
            $normalised, $StorePath)
    }

    $cert = Get-Item -LiteralPath $certPath
    $check = Test-WackSigningCertificate -Certificate $cert -ExpectedSubject $ExpectedSubject
    if (-not $check.Ok) {
        throw ("The certificate {0} in {1} cannot sign the package: {2}" -f
            $normalised, $StorePath, (($check.Reasons) -join '; '))
    }
    return $normalised
}
