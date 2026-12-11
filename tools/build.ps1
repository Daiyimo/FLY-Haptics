param([string]$Reference)

$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$output = Join-Path $root 'dist'
$target = Join-Path $root 'target'
$kitDirectories = 'Fusion','XAudioSplit','XDualSense','config','assets'
$kitName = 'Fusion-XHaptics-v3.2-Release-Windows-x64-20261123-all-formal'
$source = if ($Reference) { (Resolve-Path -LiteralPath $Reference).Path } else { Join-Path $output 'runtime' }
if (!$Reference -and !(Test-Path -LiteralPath (Join-Path $source 'Fusion\x-haptic-engine-fusion.exe') -PathType Leaf)) {
    $source = Join-Path (Split-Path -Parent $root) "BT-Haptics-reference\$kitName"
}
foreach ($file in 'Fusion\x-haptic-engine-fusion.exe','config\layout.json','XAudioSplit\app\GameAudio.Service.dll') {
    if (!(Test-Path -LiteralPath (Join-Path $source $file) -PathType Leaf)) { throw "参考包中缺少 $file。请使用 -Reference 指定 Fusion 3.2 参考包。" }
}
foreach ($directory in $kitDirectories) {
    if (!(Test-Path -LiteralPath (Join-Path $source $directory) -PathType Container)) { throw "参考包中缺少 $directory。" }
}

$hostTriple = (rustc -vV | Where-Object { $_ -like 'host:*' }) -replace '^host:\s*', ''
if ($hostTriple -notmatch 'x86_64-pc-windows-(gnu|msvc)$') {
    throw "Rust 宿主目标不是 Windows x64：$hostTriple"
}
$msvcHost = (rustup show active-toolchain | Select-Object -First 1) -replace '\s+\(.*\)$', '' -replace 'x86_64-pc-windows-gnu$', 'x86_64-pc-windows-msvc'
$installed = @(rustup target list --installed)
if ($installed -notcontains 'x86_64-pc-windows-msvc') {
    rustup target add x86_64-pc-windows-msvc
    if ($LASTEXITCODE -ne 0) { throw '安装 x86_64-pc-windows-msvc 目标失败。' }
}

$vswhere = Join-Path ${env:ProgramFiles(x86)} 'Microsoft Visual Studio/Installer/vswhere.exe'
if (Test-Path -LiteralPath $vswhere) {
    $linker = & $vswhere -latest -products '*' -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -find 'VC/Tools/MSVC/*/bin/Hostx64/x64/link.exe'
    if ($LASTEXITCODE -eq 0 -and $linker) {
        $linkerPath = if ($linker -is [string]) { $linker } else { $linker[0] }
        $env:CARGO_TARGET_X86_64_PC_WINDOWS_MSVC_LINKER = $linkerPath
    }
}

$env:RUSTUP_TOOLCHAIN = $msvcHost
New-Item -ItemType Directory -Force -Path $target | Out-Null
$sdk = Join-Path ${env:ProgramFiles(x86)} 'Windows Kits/10/bin'
$rc = Get-ChildItem -LiteralPath $sdk -Directory -ErrorAction SilentlyContinue |
    Sort-Object Name -Descending | ForEach-Object { Join-Path $_.FullName 'x64/rc.exe' } |
    Where-Object { Test-Path -LiteralPath $_ -PathType Leaf } | Select-Object -First 1
if (!$rc) { throw '找不到 Windows SDK 的 rc.exe。' }
$env:FLY_HAPTICS_WIN_RESOURCE = Join-Path $target 'FLY-Haptics.res'
Push-Location $PSScriptRoot
try {
    & $rc /nologo /fo $env:FLY_HAPTICS_WIN_RESOURCE launcher.rc
    if ($LASTEXITCODE -ne 0) { throw 'EXE 图标资源构建失败。' }
} finally {
    Pop-Location
}
Push-Location $root
try {
    cargo build --release --locked --target x86_64-pc-windows-msvc
    if ($LASTEXITCODE -ne 0) { throw "Rust 构建失败，退出代码 $LASTEXITCODE" }
} finally {
    Pop-Location
}

$exe = Join-Path $root 'target/x86_64-pc-windows-msvc/release/FLY-Haptics.exe'
New-Item -ItemType Directory -Force -Path $output | Out-Null
$archive = Join-Path $target ('fusion-' + [guid]::NewGuid().ToString('N') + '.zip')
$pending = Join-Path $target ('launch-' + [guid]::NewGuid().ToString('N') + '.exe')
$release = Join-Path $root 'FLY-Haptics.exe'
try {
    $tar = Join-Path $env:SystemRoot 'System32/tar.exe'
    & $tar -a -cf $archive --exclude 'storage.local.json' --exclude '*.migrated.bak' -C $source @kitDirectories
    if ($LASTEXITCODE -ne 0) { throw 'Fusion 打包失败。' }
    Copy-Item -LiteralPath $exe -Destination $pending
    $destination = [System.IO.File]::Open($pending, [System.IO.FileMode]::Append)
    try {
        $payload = [System.IO.File]::OpenRead($archive)
        try {
            $payload.CopyTo($destination)
            $destination.Write([BitConverter]::GetBytes([uint64]$payload.Length), 0, 8)
            $destination.Write([Text.Encoding]::ASCII.GetBytes('FLYKIT01'), 0, 8)
        } finally { $payload.Dispose() }
    } finally { $destination.Dispose() }
    Move-Item -LiteralPath $pending -Destination $release -Force
    Copy-Item -LiteralPath $release -Destination (Join-Path $output 'FLY-Haptics.exe') -Force
} finally {
    foreach ($temporary in $archive,$pending) {
        if (Test-Path -LiteralPath $temporary -PathType Leaf) { Remove-Item -LiteralPath $temporary }
    }
}
Write-Output $release
