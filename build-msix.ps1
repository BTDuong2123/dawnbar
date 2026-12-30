# Builds dist\Dawnbar_<version>_x64.msix, the package for the Microsoft Store, out of the program that build-setup.ps1 has made.
# Uses the packaging parts of Windows itself. The package is not signed: the Store does that. -MakePri is makepri.exe from the Windows
# SDK, for pictures in every size.
param([string]$MakePri, [string]$Work)
$ErrorActionPreference = 'Stop'
$root = $PSScriptRoot
$exe = Join-Path $root 'dist\Dawnbar-Setup.exe'
if (-not (Test-Path $exe)) { throw "Not found: $exe. Run build-setup.ps1 first." }
$assets = Join-Path $root 'store\package\Assets'
if (-not (Test-Path $assets)) { throw "Not found: $assets. Run store\logo.ps1 first." }
if ((Get-Content (Join-Path $root 'Cargo.toml') -Raw) -notmatch '(?m)^version = "(\d+\.\d+\.\d+)"') { throw 'No version in Cargo.toml' }
$version = $Matches[1]

Add-Type -TypeDefinition @'
using System;
using System.Runtime.InteropServices;
using System.Runtime.InteropServices.ComTypes;
public static class Msix {
    [StructLayout(LayoutKind.Sequential)] struct Settings { public int Zip32; public IntPtr Hash; }
    [ComImport, Guid("beb94909-e451-438b-b5a7-d79e767b75d8"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
    interface IFactory { IWriter CreatePackageWriter(IStream output, ref Settings settings); }
    [ComImport, Guid("9099e33b-246f-41e4-881a-008eb613f858"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
    interface IWriter {
        void AddPayloadFile([MarshalAs(UnmanagedType.LPWStr)] string name, [MarshalAs(UnmanagedType.LPWStr)] string type, int compression, IStream input);
        void Close(IStream manifest);
    }
    [DllImport("shlwapi.dll", CharSet = CharSet.Unicode, PreserveSig = false)]
    static extern IStream SHCreateStreamOnFileEx(string file, uint mode, uint attributes, bool create, IntPtr template);
    [DllImport("urlmon.dll", CharSet = CharSet.Unicode, PreserveSig = false)]
    static extern void CreateUri(string uri, uint flags, IntPtr reserved, out IntPtr result);
    public static void Pack(string folder, string[] files, string[] types, string output) {
        Settings s = new Settings();
        CreateUri("http://www.w3.org/2001/04/xmlenc#sha256", 0, IntPtr.Zero, out s.Hash);
        IFactory f = (IFactory)Activator.CreateInstance(Type.GetTypeFromCLSID(new Guid("5842a140-ff9f-4166-8f5c-62f5b7b0c781")));
        IStream o = SHCreateStreamOnFileEx(output, 0x1011, 0, true, IntPtr.Zero);
        IWriter w = f.CreatePackageWriter(o, ref s);
        for (int i = 0; i < files.Length; i++) {
            IStream one = SHCreateStreamOnFileEx(folder + "\\" + files[i], 0x20, 0, false, IntPtr.Zero);
            w.AddPayloadFile(files[i], types[i], types[i] == "image/png" ? 0 : 1, one);
            Marshal.ReleaseComObject(one);
        }
        IStream m = SHCreateStreamOnFileEx(folder + "\\AppxManifest.xml", 0x20, 0, false, IntPtr.Zero);
        w.Close(m);
        Marshal.ReleaseComObject(m); Marshal.ReleaseComObject(w); Marshal.ReleaseComObject(o); Marshal.Release(s.Hash);
    }
}
'@

# Always a new folder: Windows locks parts of one that a package was registered from. -Work names one that is to stay, for trying out.
$keep = [bool]$Work
if (-not $keep) { $Work = Join-Path ([IO.Path]::GetTempPath()) ('dawnbar-msix-' + [guid]::NewGuid().ToString('N')) }
if (Test-Path $work) { throw "Already there: $work" }
New-Item -ItemType Directory $work | Out-Null
Copy-Item $exe (Join-Path $work 'dawnbar.exe')
Copy-Item $assets $work -Recurse
$manifest = [IO.File]::ReadAllText((Join-Path $root 'store\package\AppxManifest.xml')).Replace('Version="0.0.0.0"', "Version=`"$version.0`"")
[IO.File]::WriteAllText((Join-Path $work 'AppxManifest.xml'), $manifest)
$pictures = Join-Path $work 'Assets'
if ($MakePri) {
    # Which picture is for which size of screen.
    $how = Join-Path $root 'dist\priconfig.xml'
    & $MakePri createconfig /cf $how /dq en-US /o | Out-Null
    # One index for all sizes: parts of their own are for bundles only.
    $c = [xml](Get-Content $how -Raw)
    $c.SelectNodes("//packaging") | ForEach-Object { [void]$_.ParentNode.RemoveChild($_) }
    $c.Save($how)
    & $MakePri new /pr $work /cf $how /mn (Join-Path $work 'AppxManifest.xml') /of (Join-Path $work 'resources.pri') /o | Out-Null
    if ($LASTEXITCODE -ne 0) { throw "makepri ended with $LASTEXITCODE" }
    Remove-Item $how
} else {
    'No -MakePri: one size of each picture only. Good for trying out, not for the Store.'
    foreach ($n in 'StoreLogo', 'Square44x44Logo', 'Square150x150Logo') { Copy-Item (Join-Path $pictures "$n.scale-200.png") (Join-Path $pictures "$n.png") }
    Remove-Item (Join-Path $pictures '*.scale-*.png'), (Join-Path $pictures '*.targetsize-*.png')
}
$kinds = @{ '.exe' = 'application/x-msdownload'; '.png' = 'image/png'; '.pri' = 'application/octet-stream' }
$all = @(Get-ChildItem $work -Recurse -File | Where-Object { $_.Name -ne 'AppxManifest.xml' } | Sort-Object FullName)
$files = @($all | ForEach-Object { $_.FullName.Substring($work.Length + 1) })
$types = @($all | ForEach-Object { $kinds[$_.Extension] })
$out = Join-Path $root "dist\Dawnbar_$($version)_x64.msix"
[Msix]::Pack($work, $files, $types, $out)
'{0}  {1:N2} MB  sha256 {2}' -f $out, ((Get-Item $out).Length / 1MB), (Get-FileHash $out -Algorithm SHA256).Hash.ToLower()
if (-not $keep) { Remove-Item $work -Recurse }
