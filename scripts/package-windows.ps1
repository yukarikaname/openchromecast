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
  # The official Windows player build is mpv's GPL variant - the LGPL variant exists only for the
  # libmpv library - so the package carries the GPL text and a notice beside the binary (GPL section 3).
  Copy-Item licenses/GPL-2.0.txt dist/stage/mpv/
  $mpvVersion = 'unknown'
  try { $mpvVersion = (& dist/stage/mpv/mpv.exe --version | Select-Object -First 1) } catch { }
  @"
mpv ($mpvVersion) is bundled with this package, unmodified, as a separate program: OpenChromecast
starts it as a subprocess and talks to it over an IPC socket; no mpv code is linked into
OpenChromecast, whose own license (MIT) is unaffected by mpv's.

mpv is free software distributed under the GNU General Public License version 2; the license text is
GPL-2.0.txt in this directory. Source: https://github.com/mpv-player/mpv - this build corresponds to
the upstream release named above. Full notices: THIRD_PARTY.md in the repository.
"@ | Set-Content -Encoding utf8 dist/stage/mpv/THIRD-PARTY-NOTICES.txt
  Write-Host "Bundled mpv -> dist/stage/mpv/ ($mpvDir)"
} catch {
  Write-Warning "Could not bundle mpv ($_) - artifact will rely on system mpv."
}

New-Item -ItemType Directory -Force dist/stage | Out-Null
Copy-Item $Binary dist/stage/
$outDir = Split-Path -Parent $Output
if ($outDir) { New-Item -ItemType Directory -Force $outDir | Out-Null }
Compress-Archive -Path dist/stage -DestinationPath $Output -Force
