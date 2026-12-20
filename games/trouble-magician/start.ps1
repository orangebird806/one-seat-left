param([switch]$Gnu)
$ErrorActionPreference = 'Stop'
Set-Location $PSScriptRoot
Push-Location web
try {
    if (-not (Test-Path node_modules)) { npm ci; if ($LASTEXITCODE) { throw 'Dependency installation failed' } }
    npm run build
    if ($LASTEXITCODE) { throw 'Web build failed' }
} finally { Pop-Location }
$buildArgs = @('run', '--release', '--locked', '-p', 'magician-server')
if ($Gnu) { $buildArgs = @('+1.94.0-x86_64-pc-windows-gnu') + $buildArgs + @('--target', 'x86_64-pc-windows-gnu') }
cargo @buildArgs
if ($LASTEXITCODE) { throw 'Server startup failed. See README for Windows toolchains.' }
