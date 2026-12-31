#Requires -Version 5.1
# Offline validation against a certificate SHA-256 acquired independently.
[CmdletBinding()]
param(
    [Parameter(Mandatory)][string]$Directory,
    [Parameter(Mandatory)][ValidatePattern('^[a-fA-F0-9]{64}$')][string]$CertificateSha256
)
Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'
if ($PSVersionTable.PSEdition -eq 'Desktop') { Add-Type -AssemblyName System.Security }
else { Add-Type -AssemblyName System.Security.Cryptography.Pkcs }
$base = (Resolve-Path -LiteralPath $Directory).Path
$manifest = Join-Path $base 'SHA256SUMS'
$raw = [IO.File]::ReadAllBytes($manifest)
$content = [Security.Cryptography.Pkcs.ContentInfo]::new($raw)
$signed = [Security.Cryptography.Pkcs.SignedCms]::new($content,$true)
$signed.Decode([IO.File]::ReadAllBytes("$manifest.p7s"))
if ($signed.SignerInfos.Count -ne 1 -or $null -eq $signed.SignerInfos[0].Certificate) { throw 'Expected one embedded signing certificate.' }
$signed.CheckSignature($true)
$sha = [Security.Cryptography.SHA256]::Create()
try { $pin = [BitConverter]::ToString($sha.ComputeHash($signed.SignerInfos[0].Certificate.RawData)).Replace('-','') }
finally { $sha.Dispose() }
if ($pin -ne $CertificateSha256) { throw 'Unexpected publisher certificate.' }
$seen = @{}
$version = $null
foreach ($line in ([Text.Encoding]::ASCII.GetString($raw) -split '\r?\n')) {
    if ($line -eq '') { continue }
    if ($line -notmatch '^([A-Fa-f0-9]{64})  (stars-([0-9]+\.[0-9]+\.[0-9]+(?:[.-][A-Za-z0-9.-]+)?)-windows-x64(-setup\.exe|\.zip))$') {
        throw 'Malformed release manifest.'
    }
    $expected = $Matches[1]
    $name = $Matches[2]
    $suffix = $Matches[4]
    if ($seen.ContainsKey($suffix) -or ($version -and $version -ne $Matches[3])) { throw 'Duplicate or inconsistent artifacts.' }
    $version = $Matches[3]
    $seen[$suffix] = $true
    $path = Join-Path $base $name
    $item = Get-Item -LiteralPath $path
    if ($item.Attributes -band [IO.FileAttributes]::ReparsePoint) { throw 'Refusing reparse points.' }
    if ((Get-FileHash -LiteralPath $path -Algorithm SHA256).Hash -ne $expected) { throw "Hash mismatch: $name" }
    Write-Host "Verified $name"
}
if ($seen.Count -ne 2) { throw 'Both the installer and portable bundle are required.' }
