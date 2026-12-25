# TEMPORARY: clicks through the new Preview on a CI runner. Removed before the pull request.
$ErrorActionPreference = 'Continue'
$out = 'C:\wacos-shots'; New-Item -ItemType Directory -Force $out | Out-Null
$w = 'C:\wacos-teste'; New-Item -ItemType Directory -Force $w | Out-Null
Copy-Item .github\tmp-ui\doc.pdf, .github\tmp-ui\foto.jpg, .github\tmp-ui\foto2.png, .github\tmp-ui\foto3.png $w
$bin = (Resolve-Path 'rust-teste\target\release').Path
Add-Type -AssemblyName System.Windows.Forms, System.Drawing
Add-Type @"
using System; using System.Runtime.InteropServices;
public class W {
  [StructLayout(LayoutKind.Sequential)] public struct RECT { public int L, T, R, B; }
  [StructLayout(LayoutKind.Sequential)] public struct POINT { public int X, Y; }
  [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr h);
  [DllImport("user32.dll")] public static extern bool SetCursorPos(int x, int y);
  [DllImport("user32.dll")] public static extern void mouse_event(uint f, int x, int y, uint d, IntPtr e);
  [DllImport("user32.dll")] public static extern bool MoveWindow(IntPtr h, int x, int y, int w, int ht, bool r);
  [DllImport("user32.dll")] public static extern bool GetClientRect(IntPtr h, out RECT r);
  [DllImport("user32.dll")] public static extern bool ClientToScreen(IntPtr h, ref POINT p);
  [DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern IntPtr FindWindow(string c, string t);
  [DllImport("user32.dll")] public static extern bool ShowWindow(IntPtr h, int c);
  [DllImport("kernel32.dll")] public static extern IntPtr GetConsoleWindow();
}
"@
[W]::ShowWindow([W]::GetConsoleWindow(), 6) | Out-Null
$log = New-Object System.Collections.ArrayList
function Note($t) { [void]$log.Add($t) }
function Grab {
  $b = [System.Windows.Forms.Screen]::PrimaryScreen.Bounds
  $bmp = New-Object System.Drawing.Bitmap $b.Width, $b.Height
  $g = [System.Drawing.Graphics]::FromImage($bmp); $g.CopyFromScreen(0, 0, 0, 0, $bmp.Size); $g.Dispose()
  return $bmp
}
function Shot($name) {
  Start-Sleep -Milliseconds 600
  $bmp = Grab; $bmp.Save("$out\$name.png"); $bmp.Dispose()
  if ($script:p -and $script:p.HasExited) { Note "EXITED before $name, code=$($script:p.ExitCode)" }
  elseif ($script:p) { $script:p.Refresh(); if (-not $script:p.Responding) { Note "NOT RESPONDING at $name" } }
}
function Keys($k, $ms = 900) { [System.Windows.Forms.SendKeys]::SendWait($k); Start-Sleep -Milliseconds $ms }
function Mv($x, $y) {
  # absolute move through the input stream: SetCursorPos alone leaves this runner's pointer in the middle
  $b = [System.Windows.Forms.Screen]::PrimaryScreen.Bounds
  [W]::mouse_event(0x8001, [int][math]::Ceiling($x * 65535 / ($b.Width - 1)), [int][math]::Ceiling($y * 65535 / ($b.Height - 1)), 0, [IntPtr]::Zero)
  Start-Sleep -Milliseconds 40
}
function Click($x, $y, $ms = 700) { Mv $x $y; Start-Sleep -Milliseconds 200; [W]::mouse_event(2, 0, 0, 0, [IntPtr]::Zero); Start-Sleep -Milliseconds 80; [W]::mouse_event(4, 0, 0, 0, [IntPtr]::Zero); Start-Sleep -Milliseconds $ms }
function RClick($x, $y) { Mv $x $y; Start-Sleep -Milliseconds 200; [W]::mouse_event(8, 0, 0, 0, [IntPtr]::Zero); Start-Sleep -Milliseconds 80; [W]::mouse_event(16, 0, 0, 0, [IntPtr]::Zero); Start-Sleep -Milliseconds 900 }
function Drag($x1, $y1, $x2, $y2) {
  Mv $x1 $y1; Start-Sleep -Milliseconds 200; [W]::mouse_event(2, 0, 0, 0, [IntPtr]::Zero); Start-Sleep -Milliseconds 150
  1..8 | ForEach-Object { Mv ([int]($x1 + ($x2 - $x1) * $_ / 8)) ([int]($y1 + ($y2 - $y1) * $_ / 8)) }
  [W]::mouse_event(4, 0, 0, 0, [IntPtr]::Zero); Start-Sleep -Milliseconds 800
}
function Origin { $o = New-Object W+POINT; [W]::ClientToScreen($script:h, [ref]$o) | Out-Null; return $o }
function CC($x, $y, $ms = 700) { $o = Origin; Click ($o.X + $x) ($o.Y + $y) $ms }
# the i-th tool of a PDF's markup bar
function Ferr($i) { $passo = [math]::Min(34, [math]::Max(20, ($script:wd - 130) / 20.25)); CC ([int](10 + $passo * $i + $passo / 2)) 73 }
# the white page on screen: left, top and screen pixels per PDF point (612 wide)
function Pagina($barra) {
  $o = Origin; $r = New-Object W+RECT; [W]::GetClientRect($script:h, [ref]$r) | Out-Null
  Mv ($o.X + $r.R - 3) ($o.Y + $r.B - 3); Start-Sleep -Milliseconds 500
  $bmp = Grab
  function White($x, $y) { $c = $bmp.GetPixel($x, $y); return ($c.R -ge 254 -and $c.G -ge 254 -and $c.B -ge 254) }
  $y = $o.Y + $barra + 45; $l = -1; $rr = -1
  for ($x = $o.X + 215; $x -lt $o.X + $r.R - 1; $x++) { if (White $x $y) { if ($l -lt 0) { $l = $x }; $rr = $x } elseif ($l -ge 0 -and $x - $l -gt 200) { break } }
  $t = -1
  for ($yy = $o.Y + $barra + 2; $yy -lt $o.Y + $r.B; $yy++) { if (White ($l + 8) $yy) { $t = $yy; break } }
  $bmp.Dispose()
  $k = ($rr - $l + 1) / 612.0
  Note "page left=$l top=$t right=$rr k=$([math]::Round($k,3))"
  return @{ L = $l; T = $t; K = $k }
}
function PX($pg, $x) { [int]($pg.L + $x * $pg.K) }
function PY($pg, $y) { [int]($pg.T + $y * $pg.K) }
function Abrir($argumentos) {
  $script:p = Start-Process "$bin\WacOSPreview.exe" -ArgumentList $argumentos -PassThru
  Start-Sleep 7
  $script:p.Refresh(); $script:h = $script:p.MainWindowHandle
  [W]::MoveWindow($script:h, 4, 4, 1016, 720, $true) | Out-Null
  [W]::SetForegroundWindow($script:h) | Out-Null; Start-Sleep 2
  $o = Origin; $r = New-Object W+RECT; [W]::GetClientRect($script:h, [ref]$r) | Out-Null
  $script:wd = $r.R
  Note "h=$($script:h) client at $($o.X),$($o.Y) size $($r.R)x$($r.B)"
}
function TestaPonteiro { $r = [W]::SetCursorPos(100, 100); $a1 = [System.Windows.Forms.Cursor]::Position; Mv 300 300; Start-Sleep -Milliseconds 200; $a2 = [System.Windows.Forms.Cursor]::Position; Note "SetCursorPos=$r at $a1; absolute at $a2" }
function Fechar { if ($script:p -and -not $script:p.HasExited) { Keys '^w' 2000; if (-not $script:p.HasExited) { Note 'still open after Ctrl+W'; Shot "z-still-open-$($script:p.Id)"; Stop-Process -Id $script:p.Id -Force } }; Start-Sleep 1 }

# ---------- PDF
Abrir "$w\doc.pdf"
Shot '01-pdf-open'
TestaPonteiro
$pg = Pagina 52
Drag (PX $pg 73) (PY $pg 145) (PX $pg 300) (PY $pg 145)
RClick (PX $pg 150) (PY $pg 145)
Shot '02-text-menu'
Keys '{ESC}'
Keys '^+h'
Keys '^f' ; Keys 'lazy' 1500
Shot '03-highlight-and-search'
Keys '{ESC}'
Keys '^+a' 1200
$pg = Pagina 94
Ferr 9
Drag (PX $pg 68) (PY $pg 176) (PX $pg 490) (PY $pg 196)
Ferr 4
Drag (PX $pg 300) (PY $pg 350) (PX $pg 470) (PY $pg 400)
Ferr 7
Click (PX $pg 520) (PY $pg 150) 900
Keys 'Check this' 500
Click (PX $pg 560) (PY $pg 420) 900
Shot '04-markup'
Keys '^z'; Keys '^z'
Shot '05-after-two-undos'
Keys '^y'; Keys '^y'
Keys '^+a' 800
Keys '^s' 3000
Shot '06-after-save'
Keys '{ENTER}' 2500
$py = @'
import sys, pypdf
r = pypdf.PdfReader(sys.argv[1])
t = " | ".join(p.extract_text() for p in r.pages)
a = [x.get_object()["/Subtype"] for p in r.pages for x in (p.get("/Annots") or [])]
print(f"pages={len(r.pages)} secret_occurrences={t.count('SECRET')} annots={a} bytes_secret={b'SECRET' in open(sys.argv[1],'rb').read()}")
'@
$py | Set-Content "$w\ver.py"
python -m pip install --quiet pypdf 2>&1 | Out-Null
Note "saved: $(python -I $w\ver.py $w\doc.pdf 2>&1)"
Keys '^%4' 1200
Shot '07-highlights-sidebar'
Keys '^%3' 1200
Keys '^2' 1500
Shot '08-toc-single-page'
$pg = Pagina 52
Click (PX $pg 130) (PY $pg 697) 1500
Shot '09-after-link-click'
Keys '^i' 1500
Shot '10-info'
Keys '{ESC}'
Keys '^d' 800
Keys '^%5' 1200
Shot '11-bookmarks'
Keys '^%6' 2500
Shot '12-contact-sheet'
Keys '^%2' 1200
Keys '^1' 800
CC ($script:wd - 70) 26 1200
Shot '13-more-menu'
Keys '{ESC}'
Keys '^,' 1500
Shot '14-settings'
Keys '{ESC}'
Keys '^+f' 2500
Shot '15-slideshow'
Keys '{ESC}' 1500
Fechar

# ---------- images
Abrir "$w\foto.jpg $w\foto2.png $w\foto3.png"
Shot '16-images'
Keys '^i' 2000
Shot '17-image-info'
Keys '{ESC}'
Keys '^%c' 2000
Shot '18-adjust-color'
Keys '{ESC}'
Keys '^%i' 2000
Shot '19-adjust-size'
Keys '{ESC}'
Keys '^+s' 2000
Shot '20-export'
Keys '{ESC}'
Keys '^+k' 12000
Shot '21-background-removed'
Keys '^z' 1500
Keys '^r' 1500
Keys '^s' 3000
python -m pip install --quiet pillow 2>&1 | Out-Null
Note "rotated file: $(python -c "from PIL import Image; im=Image.open(r'$w\foto.jpg'); print(im.size, dict(im.getexif()))" 2>&1)"
Shot '22-rotated-saved'
$o = Origin
Drag ($o.X + 400) ($o.Y + 160) ($o.X + 560) ($o.Y + 320)
Keys '^k' 1500
Shot '22b-crop'
Keys '^z' 1200
Keys '^+a' 1500
Shot '23-image-markup-bar'
Fechar

# ---------- with the WacOS shell running: unified toolbar and menu bar
$s = Start-Process "$bin\WacOSShell.exe" -PassThru
Start-Sleep 25
Abrir "$w\foto2.png $w\foto3.png"
Start-Sleep 3
Shot '24-shell'
Keys '^+a' 2000
Shot '25-shell-markup'
Fechar
Abrir "$w\doc.pdf"
Start-Sleep 3
Shot '26-shell-pdf'
Fechar

Write-Host "::notice title=log::$($log -join '%0A')"
