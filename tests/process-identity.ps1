param([int]$ProcessId)
$ErrorActionPreference = 'Stop'
Add-Type @'
using System;
using System.Text;
using System.Runtime.InteropServices;
public static class MouziPackageIdentity {
    [DllImport("kernel32.dll", CharSet=CharSet.Unicode)]
    public static extern int GetPackageFullName(IntPtr process, ref uint length, StringBuilder name);
}
'@
$process = Get-Process -Id $ProcessId
[uint32]$length = 0
$code = [MouziPackageIdentity]::GetPackageFullName($process.Handle, [ref]$length, $null)
if ($code -ne 122) { throw "Cannot read package identity: $code" }
$name = [Text.StringBuilder]::new([int]$length)
$code = [MouziPackageIdentity]::GetPackageFullName($process.Handle, [ref]$length, $name)
if ($code -ne 0) { throw "Cannot read package identity: $code" }
@{ pid=$ProcessId; path=$process.Path; packageFullName=$name.ToString() } | ConvertTo-Json
