# TEMPORARY: clicks through the hand-merged code on a CI runner. Removed before the pull request.
$ErrorActionPreference = 'Continue'
$out = 'C:\wacos-shots'; New-Item -ItemType Directory -Force $out | Out-Null
$bin = (Resolve-Path 'rust-teste\target\release').Path
Add-Type -AssemblyName System.Windows.Forms, System.Drawing
Add-Type @"
using System; using System.Runtime.InteropServices;
public class W {
  [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr h);
  [DllImport("user32.dll")] public static extern bool SetCursorPos(int x, int y);
  [DllImport("user32.dll")] public static extern void mouse_event(uint f, int x, int y, uint d, IntPtr e);
  [DllImport("user32.dll")] public static extern bool MoveWindow(IntPtr h, int x, int y, int w, int ht, bool r);
}
"@
function Note($t) { Write-Host "::notice::$t" }
function Shot($name) {
  $b = [System.Windows.Forms.Screen]::PrimaryScreen.Bounds
  $bmp = New-Object System.Drawing.Bitmap $b.Width, $b.Height
  $g = [System.Drawing.Graphics]::FromImage($bmp); $g.CopyFromScreen(0, 0, 0, 0, $bmp.Size)
  $bmp.Save("$out\$name.png"); $g.Dispose(); $bmp.Dispose()
}
function Keys($k, $ms = 800) { [System.Windows.Forms.SendKeys]::SendWait($k); Start-Sleep -Milliseconds $ms }
function Line($t, $ms = 1500) { Set-Clipboard -Value $t; Keys '^v' 500; Keys '{ENTER}' $ms }
function Click($x, $y) { [W]::SetCursorPos($x, $y) | Out-Null; Start-Sleep -Milliseconds 300; [W]::mouse_event(2, 0, 0, 0, [IntPtr]::Zero); Start-Sleep -Milliseconds 80; [W]::mouse_event(4, 0, 0, 0, [IntPtr]::Zero); Start-Sleep -Milliseconds 700 }
function Pings { @(Get-Process ping -ErrorAction SilentlyContinue).Count }
function Terms { @(Get-Process WacOSTerminal -ErrorAction SilentlyContinue).Count }
function OpenTerm {
  $p = Start-Process "$bin\WacOSTerminal.exe" -PassThru; Start-Sleep 12
  $p.Refresh(); [W]::MoveWindow($p.MainWindowHandle, 60, 40, 900, 640, $true) | Out-Null
  [W]::SetForegroundWindow($p.MainWindowHandle) | Out-Null; Start-Sleep 1
  Click 500 300
  return $p
}

$p = OpenTerm
Line '1..20000 | % { "line $_" }; "END-OF-FLOOD"' 300
Keys '^+t' 500
$p.Refresh(); Note "during flood: responding=$($p.Responding)"
Start-Sleep 10
Line 'ping -t 127.0.0.1' 4000
Keys '^{TAB}' 2000
Shot '1-tab1-after-flood'
Keys '^{TAB}' 1500
Shot '2-tab2-ping-kept-running'
Note "pings before close=$(Pings)"
Keys '^+w' 2000
Shot '3-ask-before-closing-tab'
Keys '{ESC}' 1500
Note "after cancel: pings=$(Pings) terminals=$(Terms)"
Keys '^+w' 2000
Keys '{ENTER}' 3000
Note "after confirm: pings=$(Pings) terminals=$(Terms)"
Shot '4-tab-closed'
Line 'ping -t 127.0.0.1' 3000
Keys '%{F4}' 2000
Shot '5-ask-before-closing-window'
Keys '{ENTER}' 4000
Note "window confirm: pings=$(Pings) terminals=$(Terms)"
$p = OpenTerm
Keys '^+t' 9000
Line 'exit' 5000
Note "after exit in tab 2: terminals=$(Terms)"
Shot '6-exit-closed-only-that-tab'
Line 'exit' 5000
Note "after exit in last tab: terminals=$(Terms)"

# Screenshot app: record a few seconds, then capture one window
$dirs = @([Environment]::GetFolderPath('Desktop'), [Environment]::GetFolderPath('MyPictures'), [Environment]::GetFolderPath('MyVideos'))
function News($since) { Get-ChildItem $dirs -Recurse -File -ErrorAction SilentlyContinue | Where-Object { $_.LastWriteTime -gt $since -and $_.Extension -in '.png', '.mp4' } | ForEach-Object { "$($_.Name) $($_.Length)" } }
$p = OpenTerm
$t0 = Get-Date
Start-Process "$bin\WacOSScreenshot.exe" '/5'; Start-Sleep 5
Shot '7-screenshot-bar'
Click 497 622
Click 709 622
Start-Sleep 5
Start-Process "$bin\WacOSScreenshot.exe" '/5'; Start-Sleep 5
Note "recording: $((News $t0) -join ' | ')"
$t1 = Get-Date
Start-Process "$bin\WacOSScreenshot.exe" '/4'; Start-Sleep 3
Keys ' ' 1000
Click 500 300
Start-Sleep 6
Note "window capture: $((News $t1) -join ' | ')"
Shot '8-after-window-capture'
