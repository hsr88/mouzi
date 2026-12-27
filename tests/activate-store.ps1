$ErrorActionPreference = 'Stop'
if ($env:RUNNER_ENVIRONMENT -ne 'github-hosted') { throw 'Isolated runner required' }
Add-Type -TypeDefinition @'
using System;
using System.Runtime.InteropServices;
[ComImport, Guid("2e941141-7f97-4756-ba1d-9decde894a3d"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
interface IApplicationActivationManager {
    [PreserveSig] int ActivateApplication([MarshalAs(UnmanagedType.LPWStr)] string appUserModelId, [MarshalAs(UnmanagedType.LPWStr)] string arguments, uint options, out uint pid);
}
[ComImport,Guid("45BA127D-10A8-46EA-8AB7-56EA9078943C")]
class ActivationManager {}
public class StartStore {
    public static uint Activate() {
        var mgr=(IApplicationActivationManager)new ActivationManager();
        uint pid;
        Marshal.ThrowExceptionForHR(mgr.ActivateApplication("hsr88.Mouzi_qwq95asahfp18!Mouzi", "--settings", 0, out pid));
        return pid;
    }
}
'@
[StartStore]::Activate()
