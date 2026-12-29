Add-Type -AssemblyName System.Windows.Forms,System.Drawing
Add-Type @"
using System; using System.Runtime.InteropServices;
public class U { [DllImport("user32.dll")] public static extern bool SetCursorPos(int x,int y); [DllImport("user32.dll")] public static extern void mouse_event(uint f,uint x,uint y,uint d,int e);
[DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h, out R r); public struct R { public int L,T,Ri,B; } [DllImport("user32.dll")] public static extern bool SetProcessDPIAware(); }
"@
[U]::SetProcessDPIAware() | Out-Null
$script:n = 0
function Snap($name) { Start-Sleep 1; $script:n++; $b=[System.Windows.Forms.Screen]::PrimaryScreen.Bounds; $i=New-Object Drawing.Bitmap $b.Width,$b.Height; $g=[Drawing.Graphics]::FromImage($i); $g.CopyFromScreen(0,0,0,0,$i.Size); $i.Save(("$PWD\out\{0:d2}-$name.png" -f $script:n)); Write-Host "== $name" }
function At($p,$x,$y,$click=$true) { $p.Refresh(); $r=New-Object U+R; [U]::GetWindowRect($p.MainWindowHandle,[ref]$r)|Out-Null; Write-Host "window $($r.L),$($r.T) $($r.Ri-$r.L)x$($r.B-$r.T)"; $px= if($x -lt 0){$r.Ri+$x}else{$r.L+$x}; [U]::SetCursorPos($px,$r.T+$y)|Out-Null; Start-Sleep -m 300; [U]::SetCursorPos($px+1,$r.T+$y)|Out-Null; if($click){[U]::mouse_event(2,0,0,0,0);Start-Sleep -m 60;[U]::mouse_event(4,0,0,0,0)}; Start-Sleep 1 }
$setup = Get-ChildItem dist\*setup.exe | Select -First 1; Write-Host "setup $setup $($setup.Length)"
Start-Process $setup "/VERYSILENT /SUPPRESSMSGBOXES" -Wait
$exe = "$env:LOCALAPPDATA\Programs\Headroom\Headroom.exe"; Get-Item $exe | Select FullName,Length; (Get-Item $exe).VersionInfo | Format-List ProductName,FileDescription,ProductVersion
& $exe --version | Out-Host
Get-Process Headroom -EA 0 | Stop-Process -Force
$p = Start-Process $exe -PassThru; Start-Sleep 8; Snap "live"
At $p 120 450 $false; Snap "hover"
$p.Refresh(); Write-Host "memory private $($p.PrivateMemorySize64/1MB) working $($p.WorkingSet64/1MB) cpu $($p.TotalProcessorTime.TotalSeconds)"; Start-Sleep 20; $p.Refresh(); Write-Host "cpu after 20s $($p.TotalProcessorTime.TotalSeconds)"
At $p -55 47; Snap "advanced"
Start-Process $exe; Start-Sleep 2; Write-Host "copies $((Get-Process Headroom).Count)"
$p.CloseMainWindow() | Out-Null; Start-Sleep 3; $p.Refresh(); Write-Host "alive after close: $(!$p.HasExited) working $($p.WorkingSet64/1MB) private $($p.PrivateMemorySize64/1MB)"; Snap "closed"
Stop-Process -Name Headroom -Force
foreach ($l in 'signal','dial','map') { $p = Start-Process $exe "--demo --look $l --mini" -PassThru; Start-Sleep 5; Snap "mini-$l"; Stop-Process $p -Force
$p = Start-Process $exe "--demo --look $l --advanced" -PassThru; Start-Sleep 5; Snap "adv-$l"; Stop-Process $p -Force }
