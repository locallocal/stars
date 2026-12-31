#Requires -Version 5.1
# Native x64 MSVC build. Never import a certificate or publish an artifact.
[CmdletBinding()]
param(
    [switch]$Unsigned,
    [switch]$Check,
    [switch]$Offline,
    [string]$CertificateThumbprint = $env:STARS_CERT_THUMBPRINT,
    [string]$TimestampUrl = $env:STARS_TIMESTAMP_URL,
    [string]$ConPtyDirectory,
    [string]$InnoCompiler
)
Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'
if ($env:OS -ne 'Windows_NT' -or -not [Environment]::Is64BitProcess) {
    throw 'Run this script from a 64-bit Windows MSVC developer shell.'
}
function Invoke-StarsReleaseTool {
    param([string]$FileName, [string[]]$Parameters)
    & $FileName @Parameters
    if ($LASTEXITCODE -ne 0) { throw "$FileName failed with exit code $LASTEXITCODE" }
}
function Set-StarsReleaseSignature {
    param([string]$Path)
    $options = @('sign','/fd','SHA256','/s','My','/sha1',$CertificateThumbprint)
    if ($TimestampUrl) { $options += @('/tr',$TimestampUrl,'/td','SHA256') }
    Invoke-StarsReleaseTool 'signtool.exe' ($options + $Path)
    Invoke-StarsReleaseTool 'signtool.exe' @('verify','/pa','/v',$Path)
}
function Test-StarsConPtyBinary {
    param([string]$Path)
    $auth = Get-AuthenticodeSignature -LiteralPath $Path
    if ($auth.Status -ne 'Valid' -or $auth.SignerCertificate.Subject -notmatch '(^|, )O=Microsoft Corporation(,|$)') {
        throw "ConPTY file does not have a valid Microsoft signature: $Path"
    }
    $reader = [System.IO.BinaryReader]::new([System.IO.File]::OpenRead($Path))
    try {
        $reader.BaseStream.Position = 0x3c
        $reader.BaseStream.Position = $reader.ReadUInt32()
        if ($reader.ReadUInt32() -ne 0x4550 -or $reader.ReadUInt16() -ne 0x8664) {
            throw "ConPTY file is not an x64 PE image: $Path"
        }
    } finally { $reader.Dispose() }
}
$root = (Resolve-Path (Join-Path $PSScriptRoot '..\..')).Path
$target = 'x86_64-pc-windows-msvc'
$oldLinker = $env:CARGO_TARGET_X86_64_PC_WINDOWS_MSVC_LINKER
$oldPrebuilt = $env:GHOSTTY_VT_PREBUILT_MSVC
$stage = $null
Push-Location $root
try {
    foreach ($tool in @('cargo.exe','rustc.exe','cl.exe','rc.exe')) {
        $null = Get-Command $tool -CommandType Application -ErrorAction Stop
    }
    if (-not $InnoCompiler) {
        $iscc = Get-Command ISCC.exe -CommandType Application -ErrorAction SilentlyContinue
        if ($iscc) { $InnoCompiler = $iscc.Source }
        else { $InnoCompiler = Join-Path ${env:ProgramFiles(x86)} 'Inno Setup 6\ISCC.exe' }
    }
    $InnoCompiler = (Resolve-Path -LiteralPath $InnoCompiler).Path
    $compilerInfo = (Get-Item -LiteralPath $InnoCompiler).VersionInfo
    if ($compilerInfo.FileMajorPart -lt 6 -or ($compilerInfo.FileMajorPart -eq 6 -and $compilerInfo.FileMinorPart -lt 3)) {
        throw 'Install Inno Setup 6.3 or newer.'
    }
    if ($env:DOCS_RS) { throw 'Unset DOCS_RS to build native libraries.' }
    $sysroot = Invoke-StarsReleaseTool 'rustc.exe' @('--print','sysroot')
    $lld = Join-Path $sysroot "lib\rustlib\$target\bin\rust-lld.exe"
    if (-not (Test-Path -LiteralPath $lld -PathType Leaf)) { throw 'Install the x64 MSVC Rust toolchain including rust-lld.' }
    $env:CARGO_TARGET_X86_64_PC_WINDOWS_MSVC_LINKER = $lld
    $env:GHOSTTY_VT_PREBUILT_MSVC = '1'
    if ($env:GHOSTTY_VT_LIB_DIR) {
        if ($env:GHOSTTY_VT_LIB_SHA256 -notmatch '^[a-fA-F0-9]{64}$') { throw 'Set a trusted GHOSTTY_VT_LIB_SHA256.' }
        $null = Get-Item -LiteralPath (Join-Path $env:GHOSTTY_VT_LIB_DIR 'ghostty-vt-static.lib')
    } elseif ($Offline) {
        if (-not $env:GHOSTTY_RELEASE_DIR -or $env:GHOSTTY_VT_PREBUILT_URL -or $env:GHOSTTY_SOURCE_DIR) {
            throw 'Provide GHOSTTY_RELEASE_DIR with the pinned Windows archive and unset source/URL overrides.'
        }
        $null = Get-Item -LiteralPath (Join-Path $env:GHOSTTY_RELEASE_DIR 'ghostty-vt-1.0.1-x86_64-windows-gnu.zip')
    }
    if ($ConPtyDirectory) {
        $ConPtyDirectory = (Resolve-Path -LiteralPath $ConPtyDirectory).Path
        foreach ($name in @('conpty.dll','OpenConsole.exe')) {
            Test-StarsConPtyBinary (Join-Path $ConPtyDirectory $name)
        }
        $null = Get-Item -LiteralPath (Join-Path $ConPtyDirectory 'LICENSE.txt')
    }
    if (-not $Unsigned) {
        $null = Get-Command signtool.exe -CommandType Application -ErrorAction Stop
        if ($CertificateThumbprint -notmatch '^[A-Fa-f0-9]{40}$') {
            throw 'Pass -CertificateThumbprint with a CurrentUser\My code-signing certificate, or use -Unsigned for development.'
        }
        if ($TimestampUrl -and ($Offline -or $TimestampUrl -notmatch '^https://[^ ]+$')) {
            throw 'Timestamping requires an explicit HTTPS endpoint and an online build.'
        }
        $cert = Get-Item -LiteralPath "Cert:\CurrentUser\My\$CertificateThumbprint"
        if (-not $cert.HasPrivateKey -or $cert.NotBefore -gt (Get-Date) -or $cert.NotAfter -le (Get-Date)) {
            throw 'A current code-signing certificate with an accessible private key is required.'
        }
        if ($PSVersionTable.PSEdition -eq 'Desktop') { Add-Type -AssemblyName System.Security }
        else { Add-Type -AssemblyName System.Security.Cryptography.Pkcs }
    }
    $flags = @('--locked')
    if ($Offline) { $flags += '--offline' }
    $json = Invoke-StarsReleaseTool 'cargo.exe' (@('metadata','--format-version','1','--no-deps') + $flags)
    $meta = $json | ConvertFrom-Json
    $version = ($meta.packages | Where-Object { $_.name -eq 'stars' }).version
    if ($version -notmatch '^\d+\.\d+\.\d+([.-][A-Za-z0-9.-]+)?$') { throw 'Unsupported release version.' }
    Write-Host "Stars $version / $target"
    if ($Check) { return }
    Invoke-StarsReleaseTool 'cargo.exe' (@('build','--release','--target',$target,'--features','desktop','--bin','stars') + $flags)
    $out = Join-Path $root 'dist\windows\x64'
    if ($Unsigned) { $out = Join-Path $out 'unsigned' }
    $null = New-Item -ItemType Directory -Force -Path $out
    $stage = Join-Path $out ([Guid]::NewGuid().ToString('N'))
    $app = Join-Path $stage 'Stars'
    $null = New-Item -ItemType Directory -Path $app -Force
    $binary = Join-Path $app 'stars.exe'
    Copy-Item -LiteralPath (Join-Path $meta.target_directory "$target\release\stars.exe") -Destination $binary
    Copy-Item -LiteralPath (Join-Path $root 'docs\hosts.md') -Destination $app
    if ($ConPtyDirectory) {
        foreach ($name in @('conpty.dll','OpenConsole.exe','LICENSE.txt')) {
            Copy-Item -LiteralPath (Join-Path $ConPtyDirectory $name) -Destination $app
        }
    }
    if ((Invoke-StarsReleaseTool $binary @('--version')) -ne "stars $version") { throw 'Executable version mismatch.' }
    if (-not $Unsigned) { Set-StarsReleaseSignature $binary }
    $base = "stars-$version-windows-x64"
    $zip = Join-Path $stage "$base.zip"
    $installer = Join-Path $stage "$base-setup.exe"
    Compress-Archive -Path $app -DestinationPath $zip -CompressionLevel Optimal
    $iss = Join-Path $PSScriptRoot 'Stars.iss'
    Invoke-StarsReleaseTool $InnoCompiler @('/Qp',"/DAppVersion=$version","/DAppDir=$app","/O$stage","/F$base-setup",$iss)
    if (-not $Unsigned) { Set-StarsReleaseSignature $installer }
    $files = @($installer,$zip)
    $manifest = Join-Path $stage 'SHA256SUMS'
    $lines = foreach ($file in $files) {
        $sum = (Get-FileHash -LiteralPath $file -Algorithm SHA256).Hash
        "$sum  $([IO.Path]::GetFileName($file))"
    }
    [IO.File]::WriteAllLines($manifest,[string[]]$lines,[Text.Encoding]::ASCII)
    $files += $manifest
    if (-not $Unsigned) {
        $content = [Security.Cryptography.Pkcs.ContentInfo]::new([IO.File]::ReadAllBytes($manifest))
        $signed = [Security.Cryptography.Pkcs.SignedCms]::new($content,$true)
        $signer = [Security.Cryptography.Pkcs.CmsSigner]::new($cert)
        $signer.DigestAlgorithm = [Security.Cryptography.Oid]::new('2.16.840.1.101.3.4.2.1')
        $signer.IncludeOption = [Security.Cryptography.X509Certificates.X509IncludeOption]::EndCertOnly
        $signed.ComputeSignature($signer)
        [IO.File]::WriteAllBytes("$manifest.p7s",$signed.Encode())
        $files += "$manifest.p7s"
        $sha = [Security.Cryptography.SHA256]::Create()
        try { $pin = [BitConverter]::ToString($sha.ComputeHash($cert.RawData)).Replace('-','') }
        finally { $sha.Dispose() }
        & (Join-Path $PSScriptRoot 'verify.ps1') -Directory $stage -CertificateSha256 $pin
        Write-Host "Certificate SHA-256: $pin"
    }
    foreach ($file in $files) { Move-Item -LiteralPath $file -Destination $out -Force }
    Write-Host "Built $out"
} finally {
    if ($stage -and (Test-Path -LiteralPath $stage)) { Remove-Item -LiteralPath $stage -Recurse -Force }
    $env:CARGO_TARGET_X86_64_PC_WINDOWS_MSVC_LINKER = $oldLinker
    $env:GHOSTTY_VT_PREBUILT_MSVC = $oldPrebuilt
    Pop-Location
}
