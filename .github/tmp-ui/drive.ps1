# TEMPORARY: menu bar, Dock and live wallpaper of the packaged programs on a CI runner.
$ErrorActionPreference = 'Continue'
$out = 'C:\wacos-shots'; New-Item -ItemType Directory -Force $out | Out-Null
$pkg = (Resolve-Path 'pkg').Path
$dest = "$env:LOCALAPPDATA\Programs\WacOS"
foreach ($d in 'bin', 'icones', 'tools') { robocopy "$pkg\$d" "$dest\$d" /E /NFL /NDL /NJH /NJS /NP | Out-Null }
$work = 'C:\wacos-teste'; New-Item -ItemType Directory -Force $work | Out-Null
function Note($t) { Write-Host "::notice::$t" }

# a web wallpaper that keeps moving, and a test video
Set-Content "$work\wall.html" -Encoding UTF8 -Value '<html><body style="margin:0;height:100vh;background:#123;overflow:hidden"><div id="b" style="position:absolute;width:220px;height:220px;border-radius:110px;background:#fa0;top:220px"></div><h1 id="t" style="color:#fff;font:64px sans-serif;position:absolute;left:40px;top:80px"></h1><script>let x=0;setInterval(()=>{x=(x+9)%1100;b.style.left=x+"px";t.textContent=new Date().toLocaleTimeString()},33)</script></body></html>'
& ffmpeg -loglevel error -y -f lavfi -i testsrc=size=640x360:rate=30 -t 8 -c:v libx264 -pix_fmt yuv420p "$work\video.mp4"

# the built-in wallpaper self-test: plays, pauses when covered, resumes, stops
foreach ($f in 'wall.html', 'video.mp4') {
  if (-not (Test-Path "$work\$f")) { Note "wallpaper test $f skipped: no file"; continue }
  $r = "$work\teste-$($f -replace '\W', '-')"
  $p = Start-Process "$dest\bin\WacOSShell.exe" -ArgumentList "--teste-papel=$work\$f", "--saida=$r" -WorkingDirectory "$dest\bin" -PassThru
  if (-not $p.WaitForExit(180000)) { Stop-Process -Id $p.Id -Force; Note "wallpaper test $f timed out" }
  $rel = @(Get-Content "$r\relatorio.txt" -Encoding UTF8 -ErrorAction SilentlyContinue)
  Note "wallpaper test $f exit=$($p.ExitCode)%0A$($rel -join '%0A')"
}

Add-Type -AssemblyName System.Windows.Forms, System.Drawing
Add-Type @"
using System; using System.Runtime.InteropServices; using System.Text; using System.Collections.Generic;
public class W {
  [DllImport("user32.dll")] public static extern bool SetProcessDPIAware();
  [DllImport("user32.dll")] public static extern bool SetCursorPos(int x, int y);
  [DllImport("user32.dll")] public static extern void mouse_event(uint f, int x, int y, uint d, IntPtr e);
  [DllImport("user32.dll")] public static extern bool ShowWindow(IntPtr h, int c);
  public delegate bool P(IntPtr h, IntPtr l);
  [DllImport("user32.dll")] public static extern bool EnumWindows(P p, IntPtr l);
  [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr h);
  [DllImport("user32.dll", CharSet = CharSet.Unicode)] public static extern int GetClassName(IntPtr h, StringBuilder s, int n);
  [StructLayout(LayoutKind.Sequential)] public struct R { public int l, t, r, b; }
  [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h, out R r);
  public static List<IntPtr> Consoles() {
    var v = new List<IntPtr>();
    EnumWindows((h, l) => { if (IsWindowVisible(h)) { var s = new StringBuilder(128); GetClassName(h, s, 128); var c = s.ToString(); if (c == "ConsoleWindowClass" || c == "CASCADIA_HOSTING_WINDOW_CLASS") v.Add(h); } return true; }, IntPtr.Zero);
    return v;
  }
  public static List<string> Windows() {
    var v = new List<string>();
    EnumWindows((h, l) => { if (IsWindowVisible(h)) { var s = new StringBuilder(128); GetClassName(h, s, 128); R r; GetWindowRect(h, out r); v.Add(s + " " + r.l + " " + r.t + " " + r.r + " " + r.b); } return true; }, IntPtr.Zero);
    return v;
  }
}
"@
[W]::SetProcessDPIAware() | Out-Null
function Grab() {
  $b = [System.Windows.Forms.Screen]::PrimaryScreen.Bounds
  $bmp = New-Object System.Drawing.Bitmap $b.Width, $b.Height
  $g = [System.Drawing.Graphics]::FromImage($bmp); $g.CopyFromScreen(0, 0, 0, 0, $bmp.Size); $g.Dispose(); $bmp
}
function Shot($name) { $b = Grab; $b.Save("$out\$name.png"); $b.Dispose() }
function Click($x, $y, $ms = 2000) { [W]::SetCursorPos($x, $y) | Out-Null; Start-Sleep -Milliseconds 400; [W]::mouse_event(2, 0, 0, 0, [IntPtr]::Zero); Start-Sleep -Milliseconds 80; [W]::mouse_event(4, 0, 0, 0, [IntPtr]::Zero); Start-Sleep -Milliseconds $ms }
function Esc { [System.Windows.Forms.SendKeys]::SendWait('{ESC}'); Start-Sleep 1 }

$cfg = "$env:APPDATA\Shell"; New-Item -ItemType Directory -Force $cfg | Out-Null
$ini = @{}
Get-Content "$cfg\ajustes.txt" -Encoding UTF8 -ErrorAction SilentlyContinue | ForEach-Object { $k, $v = ($_.TrimStart([char]0xFEFF)) -split '=', 2; if ($k) { $ini[$k] = $v } }
$ini['relogio_segundos'] = '1'
$ini['papel_dinamico'] = "$work\wall.html"
[IO.File]::WriteAllLines("$cfg\ajustes.txt", [string[]]($ini.Keys | Sort-Object | ForEach-Object { "$_=$($ini[$_])" }), (New-Object Text.UTF8Encoding $true))

function HideConsoles { foreach ($h in [W]::Consoles()) { [W]::ShowWindow($h, 6) | Out-Null } }
HideConsoles
Start-Process "$dest\bin\WacOSShell.exe" -WorkingDirectory "$dest\bin"
Start-Sleep 60
HideConsoles
# the runner's own "temporary paging file" box stays out of the way
function CloseBoxes { Get-Process rundll32, SystemPropertiesPerformance -ErrorAction SilentlyContinue | Stop-Process -Force -ErrorAction SilentlyContinue }
CloseBoxes; Start-Sleep 25; CloseBoxes; Start-Sleep 2
Note "shell running: $([bool](Get-Process WacOSShell -ErrorAction SilentlyContinue))"
Note "windows:%0A$(([W]::Windows() | Where-Object { $_ -match '^(Shell|Sequoia|WacOS|Bar)' }) -join '%0A')"
[W]::SetCursorPos(500, 400) | Out-Null
Shot '1-desktop'
Start-Sleep -Milliseconds 1500
Shot '1b-desktop-later'

# the clock with seconds: the top right corner four times, 1.3 s apart, stacked and enlarged
$w = [System.Windows.Forms.Screen]::PrimaryScreen.Bounds.Width
$stack = New-Object System.Drawing.Bitmap 900, 240
$g = [System.Drawing.Graphics]::FromImage($stack)
for ($i = 0; $i -lt 4; $i++) {
  $b = Grab
  $g.DrawImage($b, (New-Object System.Drawing.Rectangle 0, ($i * 60), 900, 56), (New-Object System.Drawing.Rectangle ($w - 450), 0, 450, 28), [System.Drawing.GraphicsUnit]::Pixel)
  $b.Dispose(); Start-Sleep -Milliseconds 1300
}
$g.Dispose(); $stack.Save("$out\2-clock.png")

Click 22 12
Shot '3-apple-menu'
Esc
Click ($w - 60) 12 3000
Shot '4-clock-clicked'
Click 500 400

# open an app from the Dock: the first icon
$dock = [W]::Windows() | Where-Object { $_ -like 'ShellDockFundo *' } | Select-Object -First 1
Note "dock window: $dock"
if ($dock) {
  $p = $dock -split ' '
  Click ([int]$p[1] + 28) ([int](([int]$p[2] + [int]$p[4]) / 2)) 10000
}
Shot '5-dock-first-icon'
$f = Get-Process WacOSFinder -ErrorAction SilentlyContinue | Where-Object { $_.MainWindowHandle -ne 0 } | Select-Object -First 1
Note "finder window after dock click: $([bool]$f)"
if (-not $f) { Start-Process "$dest\bin\WacOSFinder.exe" -ArgumentList 'C:\Windows'; Start-Sleep 12; $f = Get-Process WacOSFinder -ErrorAction SilentlyContinue | Where-Object { $_.MainWindowHandle -ne 0 } | Select-Object -First 1 }
Click 120 12
Shot '6-app-menu'
Esc

# cover the desktop, then uncover it: the live wallpaper pauses and plays again
if ($f) { [W]::ShowWindow($f.MainWindowHandle, 3) | Out-Null; Start-Sleep 12; Shot '7-maximized'; [W]::ShowWindow($f.MainWindowHandle, 6) | Out-Null; Start-Sleep 12 }
[W]::SetCursorPos(500, 400) | Out-Null
Shot '8-desktop-again'
# Launchpad (second Dock icon): search for Paint and open it
CloseBoxes
$dock = [W]::Windows() | Where-Object { $_ -like 'ShellDockFundo *' } | Select-Object -First 1
Note "dock before Launchpad: $dock"
if ($dock) {
  $p = $dock -split ' '
  Click ([int]$p[1] + 79) ([int](([int]$p[2] + [int]$p[4]) / 2)) 6000
  [System.Windows.Forms.SendKeys]::SendWait('paint'); Start-Sleep 3
  Shot '9-launchpad'
  [System.Windows.Forms.SendKeys]::SendWait('{ENTER}'); Start-Sleep 12
  Shot '9b-launched'
  Note "paint opened from Launchpad: $([bool](Get-Process mspaint -ErrorAction SilentlyContinue))"
  Get-Process mspaint -ErrorAction SilentlyContinue | Stop-Process -Force
}
Note "shell still running: $([bool](Get-Process WacOSShell -ErrorAction SilentlyContinue))"
$log = Get-ChildItem $cfg, "$dest\bin", $dest -Filter shell.log -ErrorAction SilentlyContinue | Select-Object -First 1
if ($log) {
  $l = Get-Content $log.FullName -Encoding UTF8
  Note "log, wallpaper:%0A$((@($l | Select-String 'papel din') | Select-Object -Last 14) -join '%0A')"
  Note "log, problems:%0A$((@($l | Select-String 'panic|falhou|erro|FALHA') | Select-Object -First 12) -join '%0A')"
} else { Note 'no shell.log found' }
Get-Process WacOS* -ErrorAction SilentlyContinue | Stop-Process -Force
exit 0
