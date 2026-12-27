<#
.SYNOPSIS
Builds the tuldMi Windows installer, optionally Authenticode-signed, and verifies it.

.EXAMPLE
./scripts/release.ps1 -Sign      # signed release build (needs `az login` + signer role)
./scripts/release.ps1            # unsigned local build
./scripts/release.ps1 -CpuOnly   # fallback installer without Vulkan loader dependency
./scripts/release.ps1 -BundleOnly -Sign   # package clean, staged Windows binaries on a signing runner
#>
param([switch]$Sign, [switch]$CpuOnly, [switch]$BundleOnly, [string]$TargetDir = $env:CARGO_TARGET_DIR)
$ErrorActionPreference = 'Stop'
if ($Sign -and $env:GITHUB_ACTIONS -eq 'true' -and ($env:TULDMI_SIGN_CI -ne '1' -or -not $BundleOnly)) {
    throw 'GitHub signing requires TULDMI_SIGN_CI=1 and -BundleOnly.'
}
$repo = Split-Path $PSScriptRoot -Parent
$verify = Join-Path $PSScriptRoot 'verify-windows-release.ps1'
$overlayPath = $null
$releasePath = $env:PATH
$releaseTargetDir = $env:CARGO_TARGET_DIR
$releaseGenerator = $env:CMAKE_GENERATOR
Push-Location $repo
try {
    # whisper.cpp's nested shader-generator project exceeds Windows MAX_PATH in
    # deep repository checkouts. Keep native build output at a short path.
    if (-not $TargetDir) { $TargetDir = "$env:SystemDrive\tuldmi-build" }
    $TargetDir = [IO.Path]::GetFullPath($TargetDir)
    $env:CARGO_TARGET_DIR = $TargetDir
    if (-not $CpuOnly -and -not $BundleOnly) {
        if (-not $env:CMAKE_GENERATOR) { $env:CMAKE_GENERATOR = 'Ninja' }
        if ($env:CMAKE_GENERATOR -eq 'Ninja' -and -not (Get-Command ninja -ErrorAction SilentlyContinue)) {
            throw 'The Vulkan build needs Ninja on PATH (MSVC remains the compiler). See docs/GPU.md.'
        }
        if (-not $env:VULKAN_SDK -or
            -not (Test-Path (Join-Path $env:VULKAN_SDK 'Bin\glslc.exe')) -or
            -not (Test-Path (Join-Path $env:VULKAN_SDK 'Lib\vulkan-1.lib'))) {
            throw 'The default GPU build needs the Vulkan SDK. Set VULKAN_SDK to its root, or use -CpuOnly. See docs/GPU.md.'
        }
        $env:PATH = "$(Join-Path $env:VULKAN_SDK 'Bin');$env:PATH"
    }
    $sidecars = foreach ($name in 'tuldmi-mcp', 'tuldmi-speakers') {
        Join-Path $repo "src-tauri\binaries\$name-x86_64-pc-windows-msvc.exe"
    }
    if ($BundleOnly) {
        # Build and execute app code on unprivileged runners. Here the locked
        # Tauri CLI is already installed with npm ci --ignore-scripts.
        $app = Join-Path $TargetDir 'release\tuldmi.exe'
        & $verify -Files (@($app) + $sidecars) -Unsigned -RequireX64
        $command = 'bundle'
    } else {
        # Windows PowerShell 5.1 can turn native progress on stderr into errors.
        $ErrorActionPreference = 'Continue'
        npm ci --no-audit --no-fund
        if ($LASTEXITCODE -ne 0) { throw 'npm ci failed' }
        node scripts/build-sidecars.mjs
        if ($LASTEXITCODE -ne 0) { throw 'sidecar build failed' }
        $ErrorActionPreference = 'Stop'
        $command = 'build'
    }
    $tauriArgs = @($command, '--config', 'src-tauri/tauri.bundle.conf.json')
    if ($Sign) {
        # Tauri runs signCommand for the app executable (before it is packed into the
        # installer), the uninstaller, and the installer itself. %1 is the file to sign.
        $script = (Join-Path $PSScriptRoot 'sign-windows.ps1')
        # Keep CI callbacks in the same PowerShell edition as the release job.
        # Windows PowerShell 5.1 can inherit incompatible module paths from pwsh.
        $signHost = if ($env:TULDMI_SIGN_CI -eq '1') { 'pwsh' } else { 'powershell' }
        $overlay = @{ bundle = @{ windows = @{ signCommand = @{
            cmd  = $signHost
            args = @('-NoProfile', '-NonInteractive', '-ExecutionPolicy', 'Bypass', '-File', $script, '-Files', '%1')
        } } } } | ConvertTo-Json -Depth 6 -Compress
        $overlayPath = Join-Path ([IO.Path]::GetTempPath()) "tuldmi-sign-$([guid]::NewGuid()).json"
        [IO.File]::WriteAllText($overlayPath, $overlay, (New-Object System.Text.UTF8Encoding $false))
        $tauriArgs += @('--config', $overlayPath)
    }
    if ($CpuOnly -and -not $BundleOnly) { $tauriArgs += @('--', '--no-default-features') }
    $tauri = (Get-Item -LiteralPath "$repo/node_modules/.bin/tauri.cmd").FullName
    $ErrorActionPreference = 'Continue'
    & $tauri @tauriArgs
    if ($LASTEXITCODE -ne 0) { throw "tauri $command failed" }
    $ErrorActionPreference = 'Stop'

    $version = (Get-Content package.json -Raw | ConvertFrom-Json).version
    $installer = Join-Path $TargetDir "release\bundle\nsis\tuldMi_${version}_x64-setup.exe"
    # Keep variant names distinct, including their checksum, when building both.
    $variant = if ($CpuOnly) { 'cpu' } else { 'vulkan' }
    $variantInstaller = Join-Path (Split-Path $installer -Parent) "tuldMi_${version}_x64-${variant}-setup.exe"
    Copy-Item -LiteralPath $installer -Destination $variantInstaller -Force
    $installer = $variantInstaller
    # Tauri restores the unpatched app after bundling. Check the signed app
    # and uninstaller in a fresh install on a separate Windows runner.
    & $verify -Files $installer -Unsigned:(-not $Sign)
    & $verify -Files $sidecars -RequireX64 -Unsigned:(-not $Sign)
    if (-not $BundleOnly) {
        foreach ($sidecar in $sidecars) {
            $name = (Split-Path $sidecar -Leaf) -replace '-x86_64-pc-windows-msvc.exe$', ''
            $out = & $sidecar --version
            if ($LASTEXITCODE -ne 0 -or $out -ne "$name $version") { throw "$name --version printed '$out'" }
        }
    }
    $hash = (Get-FileHash $installer -Algorithm SHA256).Hash.ToLower()
    [IO.File]::WriteAllText("$installer.sha256", "$hash  $(Split-Path $installer -Leaf)`n", (New-Object System.Text.UTF8Encoding $false))
    Write-Host "SHA-256 $hash"
} finally {
    $env:PATH = $releasePath
    $env:CARGO_TARGET_DIR = $releaseTargetDir
    $env:CMAKE_GENERATOR = $releaseGenerator
    if ($overlayPath) { Remove-Item $overlayPath -ErrorAction SilentlyContinue }
    Pop-Location
}
