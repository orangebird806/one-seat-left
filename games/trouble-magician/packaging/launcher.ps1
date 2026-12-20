param(
    [ValidateSet('lan', 'local')]
    [string]$Mode = 'lan',
    [switch]$NoBrowser
)

$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $MyInvocation.MyCommand.Path
Set-Location $root

if ($env:MAGICIAN_NO_BROWSER -eq '1') {
    $NoBrowser = $true
}

$server = Join-Path $root 'magician-server.exe'
$web = Join-Path $root 'web\dist'
$data = Join-Path $root 'data'

function Write-Banner {
    Write-Host ''
    Write-Host '  出包魔法师 · 星塔之夜 v2.1.0 · © 2026 orangebird' -ForegroundColor Yellow
    Write-Host '     本地服务器启动器' -ForegroundColor DarkGray
    Write-Host ''
}

function Test-MagicianServer([int]$port) {
    try {
        $response = Invoke-RestMethod -Uri ("http://127.0.0.1:{0}/api/health" -f $port) -TimeoutSec 1
        return ($response.ok -eq $true -and [bool]$response.ruleset)
    } catch {
        return $false
    }
}

function Test-PortAvailable([int]$port) {
    $listener = $null
    try {
        $listener = New-Object System.Net.Sockets.TcpListener([System.Net.IPAddress]::Any, $port)
        $listener.Start()
        return $true
    } catch {
        return $false
    } finally {
        if ($null -ne $listener) {
            try { $listener.Stop() } catch {}
        }
    }
}

function Get-LanAddresses {
    $addresses = @()
    try {
        $configs = @(Get-NetIPConfiguration -ErrorAction Stop | Where-Object {
            $null -ne $_.IPv4DefaultGateway -and $null -ne $_.NetAdapter -and $_.NetAdapter.Status -eq 'Up'
        })
        foreach ($config in $configs) {
            foreach ($address in @($config.IPv4Address)) {
                if ($null -ne $address -and $address.IPAddress) {
                    $addresses += $address.IPAddress
                }
            }
        }
    } catch {}
    if ($addresses.Count -eq 0) {
        try {
            $addresses = @([System.Net.Dns]::GetHostAddresses([System.Net.Dns]::GetHostName()) |
                Where-Object { $_.AddressFamily -eq [System.Net.Sockets.AddressFamily]::InterNetwork } |
                ForEach-Object { $_.IPAddressToString })
        } catch {}
    }
    return @($addresses | Where-Object {
        $_ -and $_ -notlike '127.*' -and $_ -notlike '169.254.*'
    } | Select-Object -Unique)
}

function Stop-ServerProcess($process) {
    if ($null -eq $process) { return }
    try {
        if (-not $process.HasExited) {
            Stop-Process -Id $process.Id -Force -ErrorAction SilentlyContinue
        }
    } catch {}
}

Write-Banner

if (-not (Test-Path -LiteralPath $server)) {
    Write-Host '  [错误] 找不到 magician-server.exe。' -ForegroundColor Red
    Write-Host '  请确认已完整解压压缩包，不要只解压单个文件。' -ForegroundColor Red
    exit 1
}
if (-not (Test-Path -LiteralPath (Join-Path $web 'index.html'))) {
    Write-Host '  [错误] 找不到 web\dist\index.html。' -ForegroundColor Red
    Write-Host '  请确认 web 文件夹与 magician-server.exe 在同一目录。' -ForegroundColor Red
    exit 1
}

New-Item -ItemType Directory -Force -Path $data | Out-Null

$startPort = 3000
if ($env:MAGICIAN_PORT) {
    $parsedPort = 0
    if ([int]::TryParse($env:MAGICIAN_PORT, [ref]$parsedPort) -and $parsedPort -gt 0 -and $parsedPort -le 65535) {
        $startPort = $parsedPort
    }
}

# 已经有一个本游戏的服务器在运行：直接打开它，避免同一存档目录被两个进程写入。
if (Test-MagicianServer $startPort) {
    $existing = "http://127.0.0.1:{0}/" -f $startPort
    Write-Host ("  检测到服务器已在运行：{0}" -f $existing) -ForegroundColor Green
    Write-Host '  直接打开浏览器。如需重新启动，请先关闭原来的服务器窗口。' -ForegroundColor DarkGray
    if (-not $NoBrowser) { Start-Process $existing }
    Start-Sleep -Seconds 2
    exit 0
}

$port = 0
$lastCandidate = [Math]::Min($startPort + 10, 65535)
foreach ($candidate in ($startPort..$lastCandidate)) {
    if (Test-PortAvailable $candidate) {
        $port = $candidate
        break
    }
}
if ($port -eq 0) {
    $listener = New-Object System.Net.Sockets.TcpListener([System.Net.IPAddress]::Any, 0)
    $listener.Start()
    try {
        $endpoint = [System.Net.IPEndPoint]$listener.LocalEndpoint
        $port = $endpoint.Port
    } finally {
        $listener.Stop()
    }
}

$bindAddress = if ($Mode -eq 'lan') { "0.0.0.0:{0}" -f $port } else { "127.0.0.1:{0}" -f $port }
$env:BIND_ADDR = $bindAddress
$env:DATA_DIR = $data
$env:WEB_DIR = $web

Write-Host ("  正在启动本地服务器（端口 {0}）..." -f $port) -ForegroundColor Cyan
Write-Host '  首次启动如果弹出 Windows 防火墙提示，请允许“专用网络”。' -ForegroundColor DarkGray
Write-Host ''

$process = $null
try {
    $process = Start-Process -FilePath $server -WorkingDirectory $root -NoNewWindow -PassThru

    $ready = $false
    for ($i = 0; $i -lt 80; $i++) {
        Start-Sleep -Milliseconds 250
        if ($process.HasExited) { break }
        if (Test-MagicianServer $port) {
            $ready = $true
            break
        }
    }

    if (-not $ready) {
        Write-Host ''
        Write-Host '  [错误] 服务器没有成功启动。' -ForegroundColor Red
        if ($process.HasExited) {
            Write-Host ("  服务器退出代码：{0}" -f $process.ExitCode) -ForegroundColor Red
        }
        Write-Host '  可能原因：端口被占用、文件不完整，或被杀毒软件拦截。' -ForegroundColor Yellow
        Write-Host '  可以尝试：设置环境变量 MAGICIAN_PORT=3100 后再启动。' -ForegroundColor Yellow
        exit 1
    }

    $localUrl = "http://127.0.0.1:{0}/" -f $port
    Write-Host ''
    Write-Host '  [OK] 服务器已就绪' -ForegroundColor Green
    Write-Host ("    本机地址：{0}" -f $localUrl) -ForegroundColor White

    if ($Mode -eq 'lan') {
        $lanAddresses = @(Get-LanAddresses)
        if ($lanAddresses.Count -gt 0) {
            Write-Host '    同一局域网的朋友可以打开：' -ForegroundColor White
            foreach ($address in $lanAddresses) {
                Write-Host ("      http://{0}:{1}/" -f $address, $port) -ForegroundColor Yellow
            }
        } else {
            Write-Host '    未检测到局域网地址；本机仍可正常游玩。' -ForegroundColor DarkGray
        }
    }

    Write-Host ''
    Write-Host '  想和 AI 玩：在首页点「和 AI 开一局」。' -ForegroundColor Cyan
    Write-Host '  关闭这个窗口即可停止服务器。' -ForegroundColor DarkGray
    Write-Host ''

    if (-not $NoBrowser) {
        Start-Process $localUrl
    }

    Wait-Process -Id $process.Id -ErrorAction SilentlyContinue
    Write-Host ''
    Write-Host '  服务器已停止。' -ForegroundColor DarkGray
} finally {
    Stop-ServerProcess $process
}
