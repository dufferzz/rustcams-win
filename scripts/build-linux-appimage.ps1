<#
.SYNOPSIS
Build the Ubuntu 22.04 x86_64 AppImage from Windows via Docker Desktop.

.DESCRIPTION
Builds the citadel-cctv-appimage image (glibc 2.35) and runs
scripts/package-linux-appimage.sh inside it with the dist Cargo profile.
The AppImage and its .sha256 land in dist\ on the host. Cargo's registry
and target directory stay in Docker volumes so the Windows bind mount is
not used for compilation.

.EXAMPLE
.\scripts\build-linux-appimage.ps1
#>

[CmdletBinding()]
param()

$ErrorActionPreference = "Stop"
Set-StrictMode -Version Latest
$repoRoot = (Resolve-Path (Join-Path $PSScriptRoot "..")).Path
Set-Location $repoRoot

if (-not (Get-Command docker -ErrorAction SilentlyContinue)) {
    throw "docker was not found. Install Docker Desktop and start it, then run this script again."
}

# Redirect inside cmd. PowerShell turns a native stderr redirect into an error.
cmd /c "docker info >nul 2>&1"
if ($LASTEXITCODE -ne 0) {
    throw "Docker is not running. Start Docker Desktop, wait until it is ready, then run this script again."
}

$dockerfile = Join-Path $repoRoot "docker\Dockerfile.appimage"
if (-not (Test-Path $dockerfile)) {
    throw "Missing $dockerfile"
}

Write-Host "Building citadel-cctv-appimage (Ubuntu 22.04)..."
docker build -t citadel-cctv-appimage -f $dockerfile (Join-Path $repoRoot "docker")
if ($LASTEXITCODE -ne 0) {
    throw "docker build failed with exit code $LASTEXITCODE"
}

New-Item -ItemType Directory -Path (Join-Path $repoRoot "dist") -Force | Out-Null

Write-Host "Packaging AppImage (dist profile, fat LTO)..."
# Windows checkouts are CRLF. The packager keys off its own path, so rewrite
# a temporary LF copy next to the real script and delete it afterwards.
# One line only: a multiline string in this .ps1 still contains CR.
$run = "tr -d '\r' < /src/scripts/package-linux-appimage.sh > /src/scripts/.package-linux-appimage.lf.sh && bash /src/scripts/.package-linux-appimage.lf.sh; rc=`$?; rm -f /src/scripts/.package-linux-appimage.lf.sh; exit `$rc"
docker run --rm `
    -v "${repoRoot}:/src" `
    -v citadel-cctv-cargo-registry:/root/.cargo/registry `
    -v citadel-cctv-cargo-git:/root/.cargo/git `
    -v citadel-cctv-target:/tmp/target `
    -e CARGO_TARGET_DIR=/tmp/target `
    -e CARGO_PROFILE=dist `
    -w /src `
    citadel-cctv-appimage `
    bash -lc "$run"
if ($LASTEXITCODE -ne 0) {
    throw "AppImage packaging failed with exit code $LASTEXITCODE"
}

$appimage = Join-Path $repoRoot "dist\Citadel_CCTV-linux-x86_64.AppImage"
$sha = "$appimage.sha256"
if (-not (Test-Path $appimage) -or -not (Test-Path $sha)) {
    throw "Expected $appimage and $sha"
}

# sha256sum records the path inside the container. Keep the digest and name
# the file so `sha256sum -c` works next to the AppImage.
$digest = (Get-Content $sha -Raw).Split()[0].Trim()
if ($digest -notmatch '^[0-9a-fA-F]{64}$') {
    throw "Unexpected checksum in $sha"
}
Set-Content -Path $sha -Value "$digest  Citadel_CCTV-linux-x86_64.AppImage" -NoNewline -Encoding ascii
Add-Content -Path $sha -Value "" -Encoding ascii

Write-Host ""
Write-Host "AppImage ready"
Write-Host "  $appimage"
Write-Host "  $sha"
Write-Host "On Manjaro: sudo pacman -S fuse2, then chmod +x and run the AppImage."
Write-Host "Without FUSE: APPIMAGE_EXTRACT_AND_RUN=1 ./Citadel_CCTV-linux-x86_64.AppImage"
