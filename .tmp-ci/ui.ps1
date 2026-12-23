$ErrorActionPreference = 'Continue'
Add-Type -AssemblyName System.Windows.Forms, System.Drawing
Add-Type -TypeDefinition @"
using System; using System.Runtime.InteropServices;
public class W {
  [DllImport("user32.dll")] public static extern bool SetCursorPos(int x,int y);
  [DllImport("user32.dll")] public static extern void mouse_event(uint f,int x,int y,int d,UIntPtr e);
  [DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern IntPtr FindWindow(string c, string t);
  [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr h);
  [DllImport("user32.dll")] public static extern bool MoveWindow(IntPtr h,int x,int y,int w,int hh,bool r);
}
"@
$bin = "$env:GITHUB_WORKSPACE\rust-teste\target\release"
$shots = "$env:GITHUB_WORKSPACE\shots"; New-Item -ItemType Directory -Force $shots | Out-Null
$work = "$env:RUNNER_TEMP\w"; New-Item -ItemType Directory -Force $work | Out-Null
Copy-Item "$env:GITHUB_WORKSPACE\.tmp-ci\*.pdf" $work
function Sleep2($s = 1.5) { Start-Sleep -Milliseconds ($s * 1000) }
function Jpg($b, $name) {
  $enc = [Drawing.Imaging.ImageCodecInfo]::GetImageEncoders() | ? MimeType -eq 'image/jpeg'
  foreach ($q in 70, 55, 40, 28) {
    $p = New-Object Drawing.Imaging.EncoderParameters 1
    $p.Param[0] = New-Object Drawing.Imaging.EncoderParameter ([Drawing.Imaging.Encoder]::Quality), ([long]$q)
    $small = New-Object Drawing.Bitmap 820, 615; $g2 = [Drawing.Graphics]::FromImage($small); $g2.InterpolationMode = 'HighQualityBicubic'; $g2.DrawImage($b, 0, 0, 820, 615); $g2.Dispose()
    $small.Save("$shots\$name.jpg", $enc, $p); $small.Dispose()
    if ((Get-Item "$shots\$name.jpg").Length -lt 48000) { break }
  }
}
function Shot($name) {
  $b = New-Object Drawing.Bitmap 1024, 768; $g = [Drawing.Graphics]::FromImage($b)
  $g.CopyFromScreen(0, 0, 0, 0, $b.Size); $g.Dispose(); Jpg $b $name; $b.Dispose()
}
# screen coordinates; every window is moved to 0,0 first
function Click($x, $y, [switch]$right) {
  [void][W]::SetCursorPos($x, $y); Sleep2 0.3
  $d = 2; $u = 4; if ($right) { $d = 8; $u = 16 }
  [W]::mouse_event($d, 0, 0, 0, [UIntPtr]::Zero); Sleep2 0.1; [W]::mouse_event($u, 0, 0, 0, [UIntPtr]::Zero); Sleep2 1.2
}
function Keys($k) { [Windows.Forms.SendKeys]::SendWait($k); Sleep2 0.8 }
function Open($exe, $cls, $argv, $w = 1000, $h = 720) {
  if ($argv) { $script:proc = Start-Process "$bin\$exe" -ArgumentList $argv -PassThru } else { $script:proc = Start-Process "$bin\$exe" -PassThru }
  $hw = [IntPtr]::Zero
  foreach ($i in 1..80) { $hw = [W]::FindWindow($cls, $null); if ($hw -ne [IntPtr]::Zero) { break }; Start-Sleep -Milliseconds 250 }
  Sleep2 3
  if ($hw -eq [IntPtr]::Zero) { Write-Output "::error::$exe no window (exited=$($script:proc.HasExited) code=$($script:proc.ExitCode))"; return }
  [void][W]::MoveWindow($hw, 0, 0, $w, $h, $true); [void][W]::SetForegroundWindow($hw); Sleep2 1.5
}
function CloseApp { if ($script:proc -and -not $script:proc.HasExited) { Stop-Process -Id $script:proc.Id -Force }; Sleep2 1 }

# ---------------- Photo Booth (photo mode: no camera on the runner)
Add-Type -AssemblyName System.Drawing
$n = 1
foreach ($st in 'efeitos', 'distorcoes', 'redemoinho') {
  $png = "$work\pb.png"
  Start-Process "$bin\WacOSPhotoBooth.exe" -ArgumentList '--foto', $png, '--foto-estado', $st, '--foto-tamanho', '1024x768' -Wait
  if (Test-Path $png) { $b = [Drawing.Bitmap]::FromFile($png); Jpg $b "0$n-booth-$st"; $b.Dispose(); Remove-Item $png } else { Write-Output "::error::no photo booth picture $st" }
  $n++
}

# ---------------- Terminal
Open 'WacOSTerminal.exe' 'TerminalMacJanela' @('--cmd') 900 600
Sleep2 3
Keys 'dir c:\windows{ENTER}'; Sleep2 2
Keys '^+d'; Sleep2 2
Keys 'echo after the split{ENTER}'; Sleep2 2
Shot '04-term-split'
Click 420 500 -right
Shot '05-term-menu'
Keys '{ESC}'
CloseApp
Add-Content "$env:APPDATA\Shell\ajustes.txt" 'terminal_perfil=Homebrew'
Open 'WacOSTerminal.exe' 'TerminalMacJanela' @('--cmd') 900 600
Sleep2 3; Keys 'ver{ENTER}'; Sleep2 2
Shot '06-term-homebrew'
CloseApp

# ---------------- QuickTime trim
Copy-Item C:\Windows\Media\Alarm01.wav "$work\clip.wav"
Open 'WacOSQuickTime.exe' 'QuickTimeJanela' @("`"$work\clip.wav`"") 900 600
Shot '07-qt-open'
Keys '^t'; Sleep2 2
Shot '08-qt-trim'
CloseApp
Open 'WacOSQuickTime.exe' 'QuickTimeJanela' @("`"$work\clip.wav`"") 900 600
Keys '^%+n'; Sleep2 3
Shot '09-qt-audio-no-mic'
CloseApp

# ---------------- Preview
Open 'WacOSPreview.exe' 'PreVisualizacaoJanela' @("`"$work\test.pdf`"")
Sleep2 3
Shot '10-pv-open'
Click 80 200 -right
Shot '11-pv-thumb-menu'
Keys '{ESC}'
CloseApp
Open 'WacOSPreview.exe' 'PreVisualizacaoJanela' @("`"$work\secret.pdf`"")
Sleep2 3
Shot '12-pv-password'
Keys 'wacos{ENTER}'; Sleep2 4
Shot '13-pv-unlocked'
CloseApp

# ---------------- Notes
Open 'WacOSNotes.exe' 'NotasJanela' $null
Sleep2 3
Keys '^n'; Sleep2 1
Keys 'Secret diary{ENTER}only I should read this'; Sleep2 3
Shot '14-notes-new'
Click 320 130 -right
Shot '15-notes-menu'
CloseApp
Write-Output "::notice title=files::$(((Get-ChildItem $work -Recurse | % Name) -join ', '))"
