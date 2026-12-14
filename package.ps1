#requires -Version 7.0
param(
    [string]$EngineArchive,
    [string]$BrowserArchive,
    [string]$Destination = (Join-Path $PSScriptRoot 'dist'),
    [switch]$RunTests
)
$ErrorActionPreference = 'Stop'
Set-Location $PSScriptRoot
$target = if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { Join-Path $PSScriptRoot 'target' }
$metadata = cargo metadata --format-version 1 --no-deps --locked | ConvertFrom-Json
if ($LASTEXITCODE) { throw 'cargo metadata failed' }
$name = 'nexora-assist-windows-x64'
$cache = Join-Path $target 'bundle'
$stage = Join-Path $cache ([guid]::NewGuid().ToString())
$cacheRoot = [System.IO.Path]::GetFullPath($cache)
$stageRoot = [System.IO.Path]::GetFullPath($stage)
if ([System.IO.Path]::GetDirectoryName($stageRoot) -ne $cacheRoot -or (Test-Path -LiteralPath $stageRoot)) {
    throw 'Unexpected staging path'
}
try {
$package = Join-Path $stage 'nexora-assist'
New-Item -ItemType Directory -Force -Path $Destination, $package | Out-Null
if (!$EngineArchive) {
    $EngineArchive = Join-Path $cache 'codex-0.177.4-win32-x64.tgz'
    if (!(Test-Path -LiteralPath $EngineArchive)) {
        curl.exe --fail --location --retry 3 'https://registry.npmjs.org/@openai/codex/-/codex-0.177.4-win32-x64.tgz' -o $EngineArchive
        if ($LASTEXITCODE) { throw 'Unable to download Codex' }
    }
}
$expected = '0d8b300c6fffe45e84d7f6b9835eb2999579971e7fcdd862634b48306aa3da660e0f6fcb3b7ff29ae6ea8cffc715d31f62fdcbc77d2662bcfc171fd8b1c2fe76'
if ((Get-FileHash -LiteralPath $EngineArchive -Algorithm SHA512).Hash -ne $expected) {
    throw 'Unexpected Codex SHA-512. Check the archive and pinned version.'
}
$engine = Join-Path $package 'engine'
New-Item -ItemType Directory -Path $engine | Out-Null
tar.exe -xf $EngineArchive -C $engine --strip-components 3 package/vendor/x86_64-pc-windows-msvc
if ($LASTEXITCODE -or !(Test-Path (Join-Path $engine 'bin/codex.exe'))) { throw 'Missing engine' }
if (!$BrowserArchive) {
    $BrowserArchive = Join-Path $cache 'WebView2-159.0.4402.55-x64.cab'
    if (!(Test-Path -LiteralPath $BrowserArchive)) {
        curl.exe --fail --location --retry 3 'https://msedge.sf.dl.delivery.mp.microsoft.com/filestreamingservice/files/23187849-6448-4ddb-a795-f73e2e5381e5/Microsoft.WebView2.FixedVersionRuntime.159.0.4402.55.x64.cab' -o $BrowserArchive
        if ($LASTEXITCODE) { throw 'Unable to download WebView2' }
    }
}
if ((Get-FileHash -LiteralPath $BrowserArchive -Algorithm SHA256).Hash -ne '959CD7B6A485455E48C4434C8A91D41D35D2F46412AB4C9A75DEF82320BE3FE4') { throw 'Unexpected WebView2 archive' }
$unpacked = New-Item -ItemType Directory -Path (Join-Path $stage 'webview-runtime')
expand.exe '-F:*' (Resolve-Path -LiteralPath $BrowserArchive).Path $unpacked.FullName | Out-Null
if ($LASTEXITCODE) { throw 'Cannot expand WebView2 archive' }
$runtime = Join-Path $unpacked.FullName 'Microsoft.WebView2.FixedVersionRuntime.159.0.4402.55.x64'
if (!(Test-Path -LiteralPath (Join-Path $runtime 'msedgewebview2.exe'))) { throw 'Missing runtime' }
Move-Item -LiteralPath $runtime -Destination (Join-Path $package 'browser')
if ($RunTests) {
    $env:NEXORA_ENGINE = $engine
    cargo test --release --locked -- --include-ignored --test-threads=1
    if ($LASTEXITCODE) { throw 'Tests failed' }
}
cargo build --release --locked
if ($LASTEXITCODE) { throw 'Build failed' }
Copy-Item -LiteralPath (Join-Path $target 'release/nexora-assist.exe') -Destination $package
Copy-Item -LiteralPath 'Nexora-Dot.ps1' -Destination $package
Copy-Item -LiteralPath 'LICENSE','NOTICE','README.md','DATA.md','CHANGES-1.0.0.md','licenses' -Destination $package -Recurse
$hostTriple = ((rustc -vV | Select-String '^host: ').Line -split ' ')[1]
$crates = cargo metadata --format-version 1 --filter-platform $hostTriple --locked | ConvertFrom-Json
if ($LASTEXITCODE) { throw 'Unable to determine dependency notices' }
if ($hostTriple -match 'windows-gnu') {
    $sys = $crates.packages | Where-Object name -eq 'webview2-com-sys' | Select-Object -First 1
    $loader = Join-Path (Split-Path $sys.manifest_path) 'x64/WebView2Loader.dll'
    if ((Get-FileHash -LiteralPath $loader).Hash -ne '86545B66CDB0603BC26B626FB9AD610CB6E71F28D468F5EA66DF23B03DDA96D5') { throw 'Unexpected WebView2 loader' }
    Copy-Item -LiteralPath $loader -Destination $package
}
$notices = [System.Text.StringBuilder]::new()
foreach ($crate in ($crates.packages | Sort-Object name,version)) {
    if ($crate.name -eq 'nexora-assist') { continue }
    [void]$notices.AppendLine("`n--- $($crate.name) $($crate.version) | $($crate.license) | $($crate.repository) ---")
    $dir = Split-Path $crate.manifest_path
    foreach ($file in (Get-ChildItem -LiteralPath $dir -File | Where-Object Name -Match '^(license|licence|copying|unlicense|notice)')) {
        [void]$notices.AppendLine((Get-Content -Raw -LiteralPath $file.FullName))
    }
}
Set-Content -LiteralPath (Join-Path $package 'licenses/Rust-dependencies.txt') -Value $notices.ToString() -Encoding utf8
$zip = Join-Path $Destination "$name.zip"
$pending = Join-Path $stage "$name.zip"
tar.exe -a -cf $pending -C $stage nexora-assist
if ($LASTEXITCODE) { throw 'ZIP creation failed' }
tar.exe -tf $pending | Out-Null
if ($LASTEXITCODE) { throw 'ZIP validation failed' }
$hash = (Get-FileHash -LiteralPath $pending -Algorithm SHA256).Hash.ToLowerInvariant()
Copy-Item -LiteralPath $pending -Destination $zip -Force
Set-Content -LiteralPath "$zip.sha256" -Encoding ascii -Value "$hash  $name.zip"
Write-Host "Created $zip"
} finally {
    if (Test-Path -LiteralPath $stageRoot -PathType Container) {
        $resolved = (Resolve-Path -LiteralPath $stageRoot).Path
        if ($resolved -eq $stageRoot -and [System.IO.Path]::GetDirectoryName($resolved) -eq $cacheRoot -and
            -not ((Get-Item -LiteralPath $resolved).Attributes -band [IO.FileAttributes]::ReparsePoint)) {
            Remove-Item -LiteralPath $resolved -Recurse -Force
        }
    }
}
