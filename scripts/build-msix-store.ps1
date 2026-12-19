#Requires -Version 7.0
[CmdletBinding()]
param()
$ErrorActionPreference = 'Stop'
$repo = Split-Path $PSScriptRoot -Parent
$identity = Get-Content (Join-Path $repo 'packaging/msix/identity.json') -Raw | ConvertFrom-Json
$sdk = Get-ChildItem 'C:/Program Files (x86)/Windows Kits/10/bin' -Directory |
    Where-Object { $_.Name -match '^10\.0\.\d+\.0$' } |
    Sort-Object { [version]$_.Name } -Descending |
    Where-Object { Test-Path (Join-Path $_.FullName 'x64/makeappx.exe') } |
    Select-Object -First 1
if (!$sdk) { throw 'Install the Windows SDK (MakeAppx and SignTool) first.' }
$makeappx = Join-Path $sdk.FullName 'x64/makeappx.exe'
$signtool = Join-Path $sdk.FullName 'x64/signtool.exe'
$output = Join-Path $repo ('artifacts/msix-store/' + (Get-Date -Format 'yyyyMMdd-HHmmss'))
$stage = Join-Path $output 'package'
New-Item -ItemType Directory -Path (Join-Path $stage 'Assets') -Force | Out-Null
Push-Location $repo
try {
    & npm.cmd run tauri -- build --no-bundle --features msix-store --config src-tauri/tauri.msix-store.conf.json 2>&1 |
        Tee-Object (Join-Path $output 'build.log')
    if ($LASTEXITCODE -ne 0) { throw 'Tauri MSIX Store build failed.' }
    Copy-Item 'src-tauri/target/release/mouzi-store.exe' $stage
    Copy-Item 'packaging/msix/StoreManifest.xml' (Join-Path $stage 'AppxManifest.xml')
    foreach ($asset in @('StoreLogo.png','Square150x150Logo.png','Square44x44Logo.png')) {
        Copy-Item (Join-Path 'src-tauri/icons' $asset) (Join-Path $stage 'Assets')
    }
    [xml]$manifest = Get-Content (Join-Path $stage 'AppxManifest.xml')
    if ($manifest.Package.Identity.Name -ne $identity.name -or $manifest.Package.Identity.Publisher -ne $identity.publisher) {
        throw 'Manifest identity differs from Partner Center.'
    }
    $package = Join-Path $output "Mouzi-$($manifest.Package.Identity.Version)-x64-store.msix"
    & $makeappx pack /d $stage /p $package /o 2>&1 | Tee-Object (Join-Path $output 'makeappx.log')
    if ($LASTEXITCODE -ne 0) { throw 'MSIX validation/packaging failed.' }

    $submission = $package
    $package = Join-Path $output "Mouzi-$($manifest.Package.Identity.Version)-x64-sideload-test.msix"
    Copy-Item -LiteralPath $submission -Destination $package
    # Create a short-lived signing key in memory. Never add trust to this PC.
    $rsa = [System.Security.Cryptography.RSA]::Create(2048)
    $request = [System.Security.Cryptography.X509Certificates.CertificateRequest]::new(
        $identity.publisher, $rsa, [System.Security.Cryptography.HashAlgorithmName]::SHA256,
        [System.Security.Cryptography.RSASignaturePadding]::Pkcs1)
    $request.CertificateExtensions.Add([System.Security.Cryptography.X509Certificates.X509BasicConstraintsExtension]::new($false, $false, 0, $true))
    $request.CertificateExtensions.Add([System.Security.Cryptography.X509Certificates.X509KeyUsageExtension]::new([System.Security.Cryptography.X509Certificates.X509KeyUsageFlags]::DigitalSignature, $true))
    $oids = [System.Security.Cryptography.OidCollection]::new()
    $oids.Add([System.Security.Cryptography.Oid]::new('1.3.6.1.5.5.7.3.3')) | Out-Null
    $request.CertificateExtensions.Add([System.Security.Cryptography.X509Certificates.X509EnhancedKeyUsageExtension]::new($oids, $true))
    $cert = $request.CreateSelfSigned([DateTimeOffset]::Now.AddMinutes(-5), [DateTimeOffset]::Now.AddDays(30))
    $pfx = Join-Path $output 'temporary-signing-key.pfx'
    try {
        [IO.File]::WriteAllBytes($pfx, $cert.Export([System.Security.Cryptography.X509Certificates.X509ContentType]::Pfx))
        [IO.File]::WriteAllBytes((Join-Path $output 'Mouzi-MSIX-Test.cer'), $cert.Export([System.Security.Cryptography.X509Certificates.X509ContentType]::Cert))
        & $signtool sign /fd SHA256 /f $pfx $package 2>&1 | Tee-Object (Join-Path $output 'signing.log')
        if ($LASTEXITCODE -ne 0) { throw 'MSIX signing failed.' }
        # Verify integrity without trusting the self-signed test publisher globally.
        Add-Type -AssemblyName System.Security
        Add-Type -AssemblyName System.IO.Compression.FileSystem
        $zip = [IO.Compression.ZipFile]::OpenRead($package)
        try {
            $stream = $zip.GetEntry('AppxSignature.p7x').Open()
            $buffer = [IO.MemoryStream]::new()
            $stream.CopyTo($buffer)
            $stream.Dispose()
            $bytes = $buffer.ToArray()
            $cms = [System.Security.Cryptography.Pkcs.SignedCms]::new()
            $cms.Decode([byte[]]$bytes[4..($bytes.Length-1)])
            $cms.CheckSignature($true)
            if ($cms.SignerInfos[0].Certificate.Thumbprint -ne $cert.Thumbprint) { throw 'Unexpected package signer.' }
        } finally { $zip.Dispose() }
        @{
            package = (Split-Path $package -Leaf)
            sha256 = (Get-FileHash $package -Algorithm SHA256).Hash
            certificateThumbprint = $cert.Thumbprint
            certificateExpires = $cert.NotAfter.ToUniversalTime().ToString('o')
            storeId = $identity.storeId
            packageFamilyName = $identity.packageFamilyName
            applicationVersion = (Get-Content 'package.json' -Raw | ConvertFrom-Json).version
            packageVersion = $manifest.Package.Identity.Version
            channel = 'store-submission-candidate'
            submissionPackage = (Split-Path $submission -Leaf)
            submissionSha256 = (Get-FileHash $submission -Algorithm SHA256).Hash
            trustedOnHost = $false
        } | ConvertTo-Json | Set-Content (Join-Path $output 'build-info.json')
    } finally {
        if (Test-Path -LiteralPath $pfx) { Remove-Item -LiteralPath $pfx }
        $cert.Dispose()
        $rsa.Dispose()
    }
    Copy-Item 'packaging/msix/submission' (Join-Path $output 'submission') -Recurse
    Copy-Item 'LICENSE.md' (Join-Path $output 'submission/LICENSE.md')
    Write-Host "Store upload: $submission | Local test: $package"
} finally {
    Pop-Location
}
