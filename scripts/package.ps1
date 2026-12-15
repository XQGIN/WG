<#
.SYNOPSIS
    构建 Wallhaven Go 的发布产物：NSIS 安装包与单文件便携版。

.DESCRIPTION
    步骤：
      1. 从 Cargo.toml 读取版本号（[workspace.package].version）；
      2. cargo build --release -p wallhaven-app；
      3. 暂存安装内容（主程序改名「Wallhaven Go.exe」+ locales/ + LICENSE + README.md）；
      4. 生成便携版：dist/Wallhaven Go_<版本号>.exe（单个文件，无需安装）；
      5. 调用 makensis 生成安装包：dist/Wallhaven Go_<版本号>_Setup.exe；
      6. 写出 SHA-256 校验清单。

    makensis 的查找顺序：-NsisHome → 环境变量 NSIS_HOME → PATH →
    packaging/.tools/nsis/nsis-*/Bin/makensis.exe → 常见安装位置。

.EXAMPLE
    powershell -ExecutionPolicy Bypass -File scripts/package.ps1
    powershell -ExecutionPolicy Bypass -File scripts/package.ps1 -SkipBuild
#>
[CmdletBinding()]
param(
    [switch]$SkipBuild,
    [switch]$SkipInstaller,
    [string]$NsisHome = $env:NSIS_HOME,
    [string]$OutDir
)

$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest

$root = Split-Path -Parent $PSScriptRoot          # rust/
if (-not $OutDir) { $OutDir = Join-Path $root 'dist' }

function Get-ProjectVersion {
    $toml = Get-Content -LiteralPath (Join-Path $root 'Cargo.toml') -Raw
    # 取 [workspace.package] 段里的 version。
    $section = [regex]::Match($toml, '(?ms)^\[workspace\.package\](.*?)(?=^\[|\z)')
    if (-not $section.Success) { throw 'Cargo.toml 中找不到 [workspace.package]' }
    $version = [regex]::Match($section.Groups[1].Value, '(?m)^\s*version\s*=\s*"([^"]+)"')
    if (-not $version.Success) { throw 'Cargo.toml 的 [workspace.package] 中找不到 version' }
    return $version.Groups[1].Value
}

function Resolve-Makensis {
    $candidates = @()
    if ($NsisHome) { $candidates += (Join-Path $NsisHome 'makensis.exe'), (Join-Path $NsisHome 'Bin\makensis.exe') }
    $onPath = Get-Command makensis.exe -ErrorAction SilentlyContinue
    if ($onPath) { $candidates += $onPath.Source }
    $tools = Join-Path $root 'packaging\.tools\nsis'
    if (Test-Path -LiteralPath $tools) {
        $candidates += (Get-ChildItem -LiteralPath $tools -Directory | Sort-Object Name -Descending | ForEach-Object {
            Join-Path $_.FullName 'Bin\makensis.exe'
        })
    }
    $candidates += 'C:\Program Files (x86)\NSIS\makensis.exe', 'C:\Program Files\NSIS\makensis.exe'
    foreach ($candidate in $candidates) {
        if ($candidate -and (Test-Path -LiteralPath $candidate)) { return (Resolve-Path -LiteralPath $candidate).Path }
    }
    return $null
}

$version = Get-ProjectVersion
$appName = 'Wallhaven Go'
$exeName = "$appName.exe"
Write-Host "版本：$version"

# ── 1. 构建 ────────────────────────────────────────────────────────────────
if (-not $SkipBuild) {
    Push-Location $root
    try {
        & cargo build --release -p wallhaven-app
        if ($LASTEXITCODE -ne 0) { throw "cargo build 失败（退出码 $LASTEXITCODE）" }
    }
    finally { Pop-Location }
}

$builtExe = Join-Path $root 'target\release\wallhaven-downloader.exe'
if (-not (Test-Path -LiteralPath $builtExe)) { throw "找不到构建产物：$builtExe" }

# ── 2. 暂存安装内容 ────────────────────────────────────────────────────────
$stage = Join-Path $OutDir 'stage'
if (Test-Path -LiteralPath $stage) { Remove-Item -LiteralPath $stage -Recurse -Force }
$stageApp = Join-Path $stage $appName
New-Item -ItemType Directory -Force -Path (Join-Path $stageApp 'locales') | Out-Null

Copy-Item -LiteralPath $builtExe -Destination (Join-Path $stageApp $exeName) -Force
Copy-Item -LiteralPath (Join-Path $root 'locales\zh_CN.json') -Destination (Join-Path $stageApp 'locales\zh_CN.json') -Force
Copy-Item -LiteralPath (Join-Path $root 'locales\en_US.json') -Destination (Join-Path $stageApp 'locales\en_US.json') -Force
Copy-Item -LiteralPath (Join-Path $root 'LICENSE') -Destination (Join-Path $stageApp 'LICENSE') -Force
if (Test-Path -LiteralPath (Join-Path $root 'README.md')) {
    Copy-Item -LiteralPath (Join-Path $root 'README.md') -Destination (Join-Path $stageApp 'README.md') -Force
}
Copy-Item -LiteralPath (Join-Path $root 'crates\app\assets\icon.ico') -Destination (Join-Path $stage 'icon.ico') -Force

# ── 3. 便携版：单个 exe，无需安装 ───────────────────────────────────────────
# 语言资源已编译进可执行文件（见 crates/app/src/main.rs 的内嵌回退），
# 因此这一个文件即可运行；配置与断点状态写在它所在的目录。
$portable = Join-Path $OutDir "${appName}_$version.exe"
Copy-Item -LiteralPath $builtExe -Destination $portable -Force
Write-Host "便携版：$portable"

# ── 4. NSIS 安装包 ─────────────────────────────────────────────────────────
$setup = Join-Path $OutDir "${appName}_${version}_Setup.exe"
if ($SkipInstaller) {
    Write-Host '已跳过安装包（-SkipInstaller）'
}
else {
    $makensis = Resolve-Makensis
    if (-not $makensis) {
        throw '找不到 makensis.exe。请安装 NSIS（winget install NSIS.NSIS），或把便携版 NSIS 解压到 packaging/.tools/nsis/，或用 -NsisHome 指定目录。'
    }
    Write-Host "makensis：$makensis"
    $script = Join-Path $root 'packaging\nsis\installer.nsi'
    & $makensis `
        "/DVERSION=$version" `
        "/DSTAGE_DIR=$stageApp" `
        "/DOUT_FILE=$setup" `
        "/DICON_FILE=$(Join-Path $stage 'icon.ico')" `
        "/DLICENSE_FILE=$(Join-Path $stageApp 'LICENSE')" `
        $script
    if ($LASTEXITCODE -ne 0) { throw "makensis 失败（退出码 $LASTEXITCODE）" }
    Write-Host "安装包：$setup"
}

# ── 5. 校验清单 ────────────────────────────────────────────────────────────
$artifacts = @($portable)
if (Test-Path -LiteralPath $setup) { $artifacts += $setup }
$lines = foreach ($file in $artifacts) {
    $hash = (Get-FileHash -LiteralPath $file -Algorithm SHA256).Hash.ToLowerInvariant()
    "$hash  $(Split-Path -Leaf $file)"
}
$sums = Join-Path $OutDir 'SHA256SUMS.txt'
# 不写 BOM：`sha256sum -c` 等工具会把 BOM 当成哈希的一部分。
[System.IO.File]::WriteAllLines($sums, [string[]]$lines, (New-Object System.Text.UTF8Encoding($false)))
Write-Host "校验清单：$sums"
