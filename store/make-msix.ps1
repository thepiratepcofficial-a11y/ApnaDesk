# Packs the built app as an MSIX for Microsoft Store. It is not signed here:
# Microsoft signs it after the Store review, and only that copy can be installed.
param(
  [Parameter(Mandatory)] [string] $Payload,
  [Parameter(Mandatory)] [string] $Output
)
$ErrorActionPreference = 'Stop'

foreach ($n in 'STORE_IDENTITY_NAME', 'STORE_PUBLISHER', 'STORE_PUBLISHER_NAME') {
  if (-not [Environment]::GetEnvironmentVariable($n)) { throw "$n is not set. Copy it from Partner Center > Product identity." }
}

# The Store does not accept versions that start with 0, and keeps the last number
# for itself: 0.1.5 becomes 1.1.5.0, and 1.2.3 becomes 1.102.3.0.
$v = [version](Get-Content "$PSScriptRoot\..\apnadesk-assets\VERSION" -Raw).Trim()
$version = "1.$($v.Major * 100 + $v.Minor).$($v.Build).0"

$stage = Join-Path $PSScriptRoot 'stage'
if (Test-Path $stage) { Remove-Item -Recurse -Force $stage }
Copy-Item -Recurse $Payload $stage
Copy-Item -Recurse "$PSScriptRoot\Assets" "$stage\Assets"
Remove-Item "$stage\Assets\Listing300x300.png"
Copy-Item "$PSScriptRoot\..\LICENCE" $stage

$xml = Get-Content "$PSScriptRoot\AppxManifest.xml" -Raw
foreach ($pair in @(
    @('{IDENTITY_NAME}', $env:STORE_IDENTITY_NAME), @('{PUBLISHER}', $env:STORE_PUBLISHER),
    @('{PUBLISHER_NAME}', $env:STORE_PUBLISHER_NAME), @('{VERSION}', $version))) {
  $xml = $xml.Replace($pair[0], [Security.SecurityElement]::Escape($pair[1]))
}
[IO.File]::WriteAllText("$stage\AppxManifest.xml", $xml)

$tools = Get-ChildItem "${env:ProgramFiles(x86)}\Windows Kits\10\bin\10.*\x64\makeappx.exe" |
  Sort-Object { [version]$_.Directory.Parent.Name } | Select-Object -Last 1
if (-not $tools) { throw 'makeappx.exe was not found (Windows SDK)' }
New-Item -ItemType Directory -Force (Split-Path $Output) | Out-Null
& $tools.FullName pack /o /h SHA256 /d $stage /p $Output
if ($LASTEXITCODE -ne 0) { throw "makeappx failed: $LASTEXITCODE" }
Write-Host "Store package version $version"
