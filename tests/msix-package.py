"""Validate MSIX payload hashes, desktop manifest, and x64 executable without installing."""
import base64
import hashlib
import json
from pathlib import Path
import struct
import sys
import xml.etree.ElementTree as ET
import zipfile

package = Path(sys.argv[1])
store = '--store' in sys.argv
identity = json.loads((Path(__file__).parents[1] / "packaging/msix/identity.json").read_text())
ns = {"m": "http://schemas.microsoft.com/appx/manifest/foundation/windows10",
      "b": "http://schemas.microsoft.com/appx/2010/blockmap",
      "uap": "http://schemas.microsoft.com/appx/manifest/uap/windows10",
      "r": "http://schemas.microsoft.com/appx/manifest/foundation/windows10/restrictedcapabilities"}
with zipfile.ZipFile(package) as z:
    assert z.testzip() is None, "ZIP CRC error"
    manifest = ET.fromstring(z.read("AppxManifest.xml"))
    ident = manifest.find("m:Identity", ns)
    assert ident.attrib["Name"] == identity["name"]
    assert ident.attrib["Publisher"] == identity["publisher"]
    assert ident.attrib["ProcessorArchitecture"] == "x64"
    assert ident.attrib["Version"] == ("1.3.0.0" if store else "1.2.2.0")
    app = manifest.find("m:Applications/m:Application", ns)
    assert app.attrib["EntryPoint"] == "Windows.FullTrustApplication"
    assert app.attrib["Executable"] == ("mouzi-store.exe" if store else "mouzi-msix-test.exe")
    assert manifest.find("m:Capabilities/r:Capability", ns).attrib["Name"] == "runFullTrust"
    if store:
        desktop = "{http://schemas.microsoft.com/appx/manifest/desktop/windows10}"
        extension = app.find(f"m:Extensions/{desktop}Extension", ns)
        assert extension.attrib["Category"] == "windows.startupTask"
        assert extension.attrib["Executable"] == "mouzi-store.exe"
        assert extension.attrib["{http://schemas.microsoft.com/appx/manifest/uap/windows10/10}Parameters"] == "--autostart"
        assert extension.find(f"{desktop}StartupTask").attrib == {"TaskId": "MouziStartup", "Enabled": "false", "DisplayName": "Mouzi"}
        assert manifest.find("m:Properties/m:DisplayName", ns).text == "Mouzi"
    else:
        assert manifest.find("m:Applications/m:Application/m:Extensions", ns) is None
    exe = z.read(app.attrib["Executable"])
    pe = struct.unpack_from("<I", exe, 0x3C)[0]
    assert exe[pe:pe + 4] == b"PE\0\0"
    assert struct.unpack_from("<H", exe, pe + 4)[0] == 0x8664
    for name, dimension in [("Square44x44Logo.png", 44), ("Square150x150Logo.png", 150), ("StoreLogo.png", 50)]:
        png = z.read("Assets/" + name)
        assert png[:8] == b"\x89PNG\r\n\x1a\n"
        assert struct.unpack_from(">II", png, 16) == (dimension, dimension)
    blocks = ET.fromstring(z.read("AppxBlockMap.xml"))
    assert blocks.attrib["HashMethod"].endswith("sha256")
    checked = 0
    for file in blocks.findall("b:File", ns):
        payload = z.read(file.attrib["Name"].replace("\\", "/"))
        assert len(payload) == int(file.attrib["Size"])
        entries = file.findall("b:Block", ns)
        assert len(entries) == max(1, (len(payload) + 65535) // 65536)
        for i, block in enumerate(entries):
            digest = hashlib.sha256(payload[i * 65536:(i + 1) * 65536]).digest()
            assert digest == base64.b64decode(block.attrib["Hash"]), file.attrib["Name"]
            checked += 1
    if store and package.name.endswith('-store.msix'):
        assert 'AppxSignature.p7x' not in z.namelist(), 'Store submission must not contain the temporary sideload certificate'
    else:
        assert z.read("AppxSignature.p7x")[:4] == b"PKCX"
    assert not any(name.lower().endswith((".pfx", ".p12", ".db")) for name in z.namelist())
print(f"PASS: identity, manifest, x64 PE, icons, {checked} SHA-256 blocks, signature entry; no private key/database in package")
