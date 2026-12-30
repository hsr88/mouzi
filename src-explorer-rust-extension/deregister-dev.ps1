param([switch]$RestartExplorer)

& (Join-Path $PSScriptRoot 'install.ps1') -Action Remove -RestartExplorer:$RestartExplorer
