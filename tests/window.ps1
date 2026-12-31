# The window on a real Windows screen: moved by the row of tabs, made as large as the screen by its button, back, and closed. Fails when it does not.
$ErrorActionPreference = "Stop"
Add-Type -AssemblyName System.Drawing, System.Windows.Forms
Add-Type @"
using System; using System.Runtime.InteropServices;
public static class U {
  [StructLayout(LayoutKind.Sequential)] public struct R { public int L, T, Ri, B; }
  [DllImport("user32.dll")] public static extern bool SetProcessDPIAware();
  [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h, out R r);
  [DllImport("user32.dll")] public static extern bool GetClientRect(IntPtr h, out R r);
  [DllImport("user32.dll")] public static extern bool IsZoomed(IntPtr h);
  [DllImport("user32.dll")] public static extern bool IsIconic(IntPtr h);
  [DllImport("user32.dll")] public static extern bool ShowWindow(IntPtr h, int n);
  [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr h);
  [DllImport("user32.dll")] public static extern bool SetWindowPos(IntPtr h, IntPtr z, int x, int y, int w, int e, uint f);
  [DllImport("user32.dll")] public static extern bool SetCursorPos(int x, int y);
  [DllImport("user32.dll")] public static extern void mouse_event(uint f, int x, int y, uint d, UIntPtr e);
}
"@
[U]::SetProcessDPIAware() | Out-Null
function Shot($n) { $b = [System.Windows.Forms.Screen]::PrimaryScreen.Bounds; $p = New-Object System.Drawing.Bitmap $b.Width, $b.Height; $g = [System.Drawing.Graphics]::FromImage($p); $g.CopyFromScreen(0, 0, 0, 0, $p.Size); $p.Save("$PWD/windows-$n.png"); $g.Dispose(); $p.Dispose() }
function Rect { $r = New-Object U+R; [U]::GetWindowRect($script:h, [ref]$r) | Out-Null; $r }
function To($x, $y) { [U]::SetCursorPos($x, $y) | Out-Null; Start-Sleep -Milliseconds 350 }
function Down { [U]::mouse_event(2, 0, 0, 0, [UIntPtr]::Zero); Start-Sleep -Milliseconds 120 }
function Up { [U]::mouse_event(4, 0, 0, 0, [UIntPtr]::Zero); Start-Sleep -Milliseconds 700 }
function Must($t, $what) { if ($t) { "ok   $what" } else { Shot "failed"; throw "NOT: $what" } }

$d = "$env:APPDATA/io.github.yoshida-kd.datspin-pdf"; New-Item -ItemType Directory -Force $d | Out-Null
'{"at":[60,50],"size":[820,560],"max":false,"scale":1,"files":{},"lang":2}' | Set-Content -Encoding ascii "$d/native.json"
$env:DATSPIN_PDFIUM = "$PWD/third_party/pdfium/pdfium.dll"
$a = Start-Process -PassThru "target/release/datspin-pdf.exe" "`"$PWD/tests/data/page.pdf`""
for ($i = 0; $i -lt 60 -and $a.MainWindowHandle -eq 0; $i++) { Start-Sleep -Milliseconds 250; $a.Refresh() }
$script:h = $a.MainWindowHandle; Start-Sleep 2; [U]::SetForegroundWindow($h) | Out-Null
# above the others, whatever comes to the front
[U]::SetWindowPos($h, [IntPtr](-1), 0, 0, 0, 0, 3) | Out-Null
$c = New-Object U+R; [U]::GetClientRect($h, [ref]$c) | Out-Null; $r = Rect
"window $($r.Ri - $r.L) x $($r.B - $r.T) at $($r.L), $($r.T); inside $($c.Ri) x $($c.B); screen $([System.Windows.Forms.Screen]::PrimaryScreen.Bounds)"
Shot "1-start"
Must ($c.Ri -eq 820 -and $c.B -eq 560) "as large inside as it was left"
Must (($r.B - $r.T) - $c.B -lt 20) "no bar of the system's above"
# moved by the free part of the row
To ($r.L + 480) ($r.T + 20); Down; To ($r.L + 520) ($r.T + 50); To ($r.L + 540) ($r.T + 60); Up; $n = Rect
Must ([Math]::Abs($n.L - $r.L - 60) -lt 12 -and [Math]::Abs($n.T - $r.T - 40) -lt 12) "moved by the row ($($n.L - $r.L), $($n.T - $r.T))"
Must (($n.Ri - $n.L) -eq ($r.Ri - $r.L)) "its size stayed"
$r = $n
# the pointer on the closing button, then the full size
To ($r.Ri - 30) ($r.T + 20); Shot "2-close-pointed"
To ($r.Ri - 78) ($r.T + 20); Start-Sleep 1; Shot "3-full-pointed"; Down; Up; Start-Sleep 1
Must ([U]::IsZoomed($h)) "the full size by its button"; Shot "4-full"
$w = [System.Windows.Forms.Screen]::PrimaryScreen.WorkingArea
To ($w.Right - 69) 15; Down; Up; Must (-not [U]::IsZoomed($h)) "and back"
# twice on the row
$r = Rect; To ($r.L + 480) ($r.T + 20); Down; [U]::mouse_event(4, 0, 0, 0, [UIntPtr]::Zero); Down; Up; Must ([U]::IsZoomed($h)) "twice on the row: the full size"
To ($w.Right - 69) 15; Down; Up; $r = Rect
To ($r.Ri - 124) ($r.T + 20); Down; Up; Must ([U]::IsIconic($h)) "small by its button"
[U]::ShowWindow($h, 9) | Out-Null; Start-Sleep 1; $r = Rect
# the edge at the top
To ($r.L + 420) ($r.T + 1); Down; To ($r.L + 420) ($r.T + 21); To ($r.L + 420) ($r.T + 31); Up; $n = Rect
Must (($n.T - $r.T) -gt 15 -and $n.B -eq $r.B) "pulled at the top edge ($($n.T - $r.T))"; Shot "5-end"
To ($n.Ri - 30) ($n.T + 20); Down; Up; $a.WaitForExit(5000) | Out-Null; Must $a.HasExited "closed by its button"
