param(
    [switch]$RestartExplorer,
    [string]$InstallDirectory
)

& (Join-Path $PSScriptRoot 'install.ps1') -Action Remove @PSBoundParameters
