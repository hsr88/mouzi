param([switch]$RestartExplorer)

$ErrorActionPreference = 'Stop'
Push-Location -LiteralPath $PSScriptRoot
try {
    & cargo build --locked
    if ($LASTEXITCODE -ne 0) { throw "Cargo failed with exit code $LASTEXITCODE." }
    $dll = Join-Path $PSScriptRoot 'target\x86_64-pc-windows-msvc\debug\mouzi_explorer_rust_extension.dll'
    & (Join-Path $PSScriptRoot 'install.ps1') -Action Install -DllPath $dll -Version 'dev' -RestartExplorer:$RestartExplorer
}
finally {
    Pop-Location
}
