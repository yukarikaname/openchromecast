# Package the Windows desktop binary as a zip, with a portable mpv beside it when winget can fetch one.
#
#   pwsh scripts/package-windows.ps1 -Binary <exe> -Output <zip>
#
# Self-contained: the package carries a portable mpv so users do not have to install anything. (The winget
# CI.MSVC build is portable: mpv.exe with ffmpeg statically linked + a few DLLs.) Best-effort: if the fetch
# fails, the artifact still ships and falls back to a system mpv.
param(
  [Parameter(Mandatory = $true)][string]$Binary,
  [Parameter(Mandatory = $true)][string]$Output
)

$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
Set-Location $root

try {
  winget install --id mpv-player.mpv-CI.MSVC --exact --silent --accept-package-agreements --accept-source-agreements --disable-interactivity
  New-Item -ItemType Directory -Force dist/stage/mpv | Out-Null
  $mpvDir = (Get-ChildItem "$env:LOCALAPPDATA\Microsoft\WinGet\Packages" -Recurse -Filter mpv.exe -ErrorAction Stop | Select-Object -First 1).DirectoryName
  Get-ChildItem $mpvDir -File | Where-Object { $_.Name -ne 'mpv.pdb' } | Copy-Item -Destination dist/stage/mpv/
  Write-Host "Bundled mpv -> dist/stage/mpv/ ($mpvDir)"
} catch {
  Write-Warning "Could not bundle mpv ($_) - artifact will rely on system mpv."
}

New-Item -ItemType Directory -Force dist/stage | Out-Null
Copy-Item $Binary dist/stage/
$outDir = Split-Path -Parent $Output
if ($outDir) { New-Item -ItemType Directory -Force $outDir | Out-Null }
Compress-Archive -Path dist/stage -DestinationPath $Output -Force
