$ErrorActionPreference = 'Continue'
Add-Type -AssemblyName System.Windows.Forms, System.Drawing, System.Security
Add-Type -TypeDefinition @"
using System; using System.Runtime.InteropServices;
public class W {
  [DllImport("advapi32.dll", CharSet=CharSet.Unicode)] public static extern bool LogonUser(string u, string d, string p, int type, int prov, out IntPtr tok);
  [DllImport("user32.dll")] public static extern bool SetCursorPos(int x,int y);
  [DllImport("user32.dll")] public static extern void mouse_event(uint f,int x,int y,uint d,UIntPtr e);
  [DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern IntPtr FindWindow(string c, string t);
  [DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern IntPtr FindWindowEx(IntPtr p, IntPtr a, string c, string t);
  [DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern int GetWindowText(IntPtr h, System.Text.StringBuilder s, int n);
  [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr h);
  [DllImport("user32.dll")] public static extern bool ClientToScreen(IntPtr h, ref POINT p);
  [DllImport("user32.dll")] public static extern bool ShowWindow(IntPtr h,int c);
  [DllImport("user32.dll")] public static extern bool PostMessage(IntPtr h,uint m,IntPtr w,IntPtr l);
  [DllImport("user32.dll")] public static extern bool IsWindow(IntPtr h);
  [DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern uint RegisterClipboardFormat(string s);
  [DllImport("user32.dll")] public static extern bool IsClipboardFormatAvailable(uint f);
  [StructLayout(LayoutKind.Sequential)] public struct POINT { public int X; public int Y; }
}
"@
$bin = "$env:GITHUB_WORKSPACE\rust-teste\target\release"
$shots = "$env:GITHUB_WORKSPACE\shots"; New-Item -ItemType Directory -Force $shots | Out-Null
$script:checks = @()
function Check($name, $ok, $extra = '') { $script:checks += "$(if ($ok) {'PASS'} else {'FAIL'}) $name $extra" }
function Sleep2($s = 1.5) { Start-Sleep -Milliseconds ($s * 1000) }
function Shot($name) {
  $b = New-Object Drawing.Bitmap 1024, 768; $g = [Drawing.Graphics]::FromImage($b)
  $g.CopyFromScreen(0, 0, 0, 0, $b.Size); $g.Dispose()
  $enc = [Drawing.Imaging.ImageCodecInfo]::GetImageEncoders() | ? MimeType -eq 'image/jpeg'
  foreach ($q in 70, 55, 40, 28) {
    $p = New-Object Drawing.Imaging.EncoderParameters 1
    $p.Param[0] = New-Object Drawing.Imaging.EncoderParameter ([Drawing.Imaging.Encoder]::Quality), ([long]$q)
    $small = New-Object Drawing.Bitmap 820, 615; $g2 = [Drawing.Graphics]::FromImage($small); $g2.InterpolationMode = 'HighQualityBicubic'; $g2.DrawImage($b, 0, 0, 820, 615); $g2.Dispose()
    $small.Save("$shots\$name.jpg", $enc, $p); $small.Dispose()
    if ((Get-Item "$shots\$name.jpg").Length -lt 55000) { break }
  }
  $b.Dispose()
}
function Click($h, $x, $y) {
  $p = New-Object W+POINT; $p.X = $x; $p.Y = $y; [void][W]::ClientToScreen($h, [ref]$p)
  [void][W]::SetCursorPos($p.X, $p.Y); Sleep2 0.2
  [W]::mouse_event(2, 0, 0, 0, [UIntPtr]::Zero); [W]::mouse_event(4, 0, 0, 0, [UIntPtr]::Zero); Sleep2 0.8
}
function Keys($k) { [Windows.Forms.SendKeys]::SendWait($k); Sleep2 0.6 }
function WaitWindow($cls, $sec = 30) {
  foreach ($i in 1..($sec * 4)) { $h = [W]::FindWindow($cls, [NullString]::Value); if ($h -ne [IntPtr]::Zero) { return $h }; Start-Sleep -Milliseconds 250 }
  return [IntPtr]::Zero
}

# a throwaway password for the runner's account, so the Passwords app can be unlocked for real
$pw = 'Wacos-Teste26'
net user $env:USERNAME $pw | Out-Null
Check 'account password set' ($LASTEXITCODE -eq 0)
$tok = [IntPtr]::Zero
Check 'sign in once with the new password' ([W]::LogonUser($env:USERNAME, '.', $pw, 2, 0, [ref]$tok))
function RoundTrip { try { $c = [Security.Cryptography.ProtectedData]::Protect([byte[]](1,2,3), $null, 'CurrentUser'); ([Security.Cryptography.ProtectedData]::Unprotect($c, $null, 'CurrentUser')).Length -eq 3 } catch { $false } }
if (-not (RoundTrip)) {
  Write-Output "::notice::DPAPI broke after the password reset; making a new master key"
  Remove-Item "$env:APPDATA\Microsoft\Protect\S-*" -Recurse -Force
}
Check 'DPAPI works after the password reset' (RoundTrip)

# seed the vault the way Safari stores it
$dir = "$env:APPDATA\Shell\Safari"; New-Item -ItemType Directory -Force $dir | Out-Null
$json = '[{"id":"a1","site":"apple.com","usuario":"alex@example.com","senha":"tmq7pk-Rvnbxa-hcsdwe","mudado":1797000000},{"id":"a2","site":"example.org","usuario":"alex","senha":"senha123","mudado":1760000000},{"id":"a3","site":"github.com","usuario":"alex","senha":"kf7mhq-vrtbzp-Ydcauw","mudado":1790000000}]'
[IO.File]::WriteAllBytes("$dir\senhas.dat", [Security.Cryptography.ProtectedData]::Protect([Text.Encoding]::UTF8.GetBytes($json), $null, 'CurrentUser'))
function Vault { [Text.Encoding]::UTF8.GetString([Security.Cryptography.ProtectedData]::Unprotect([IO.File]::ReadAllBytes("$dir\senhas.dat"), $null, 'CurrentUser')) | ConvertFrom-Json }

# ---------------- Passwords
$p = Start-Process "$bin\WacOSPasswords.exe" -PassThru
$h = WaitWindow 'WacOSPasswordsJanela'
Check 'Passwords window opens' ($h -ne [IntPtr]::Zero)
Sleep2 4; [void][W]::SetForegroundWindow($h); Sleep2 1
Shot '01-locked'
Keys 'wrong-password{ENTER}'; Sleep2 3
Shot '02-wrong'
Keys "$pw{ENTER}"; Sleep2 4
Shot '03-unlocked'
Check 'the vault Safari saved still opens after unlocking' (@(Vault | % { $_ }).Count -eq 3 -and -not (Get-ChildItem "$dir\senhas-ilegivel-*"))
# new password: "+", site, Tab, user, then "Create Strong Password" and Save
Click $h 474 26
Keys 'https://www.Test-Site.com/login{TAB}'; Keys 'jarrett-test'
Click $h 608 300
Shot '04-new'
Click $h 890 373; Sleep2 2
Shot '05-saved'
$v = @(Vault | % { $_ })
$new = $v | ? site -eq 'test-site.com'
Check 'new entry saved in Safari vault' ($null -ne $new -and $new.usuario -eq 'jarrett-test' -and $new.senha.Length -eq 20) "entries=$($v.Count)"
# copy the password of the selected (new) entry
Set-Clipboard 'before'
Click $h 895 202
$clip = Get-Clipboard -Raw
Check 'copy puts the password on the clipboard' ($clip -eq $new.senha)
$ex = [W]::RegisterClipboardFormat('ExcludeClipboardContentFromMonitorProcessing')
Check 'copy is marked to stay out of clipboard history' ([W]::IsClipboardFormatAvailable($ex))
# search while typing
Click $h 300 26; Keys 'git'
Shot '06-search'
Keys '{ENTER}'; Click $h 300 26; Keys '^a{DEL}{ENTER}'
# security view
Click $h 100 105; Sleep2 1
Shot '07-security'
Click $h 100 71
# delete the first entry in the list (apple.com): row 1, Delete button, confirm
Click $h 350 82
Click $h 594 299
Shot '08-confirm'
Keys '{LEFT}{ENTER}'; Sleep2 2
$v = @(Vault | % { $_ })
$gone = -not ($v | ? id -eq 'a1')
Check 'delete removes the entry' $gone "entries=$($v.Count)"
$del = Get-Content "$dir\senhas_apagadas.txt" -ErrorAction SilentlyContinue
Check 'delete is recorded for sync' ($del -contains 'a1') "$del"
# locking: minimise, restore
[void][W]::ShowWindow($h, 6); Sleep2 1; [void][W]::ShowWindow($h, 9); Sleep2 1; [void][W]::SetForegroundWindow($h); Sleep2 1
Shot '09-locked-again'
[void][W]::PostMessage($h, 0x10, [IntPtr]::Zero, [IntPtr]::Zero); Sleep2 4
Check 'Passwords exits on close' $p.HasExited
$clip = Get-Clipboard -Raw
Check 'copied password is cleared on exit' ($clip -ne $new.senha)

# ---------------- iCloud apps
$env:WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS = '--remote-debugging-port=9222'
$pages = Start-Process "$bin\WacOSPages.exe" -PassThru
$hp = WaitWindow 'WacOSPagesJanela'
Check 'Pages window opens' ($hp -ne [IntPtr]::Zero)
Sleep2 25; [void][W]::SetForegroundWindow($hp); Sleep2 1
Shot '10-pages'
function Cdp($expr) { $o = node "$env:GITHUB_WORKSPACE\.tmp-ci\cdp.mjs" $expr 2>&1 | Out-String; return $o.Trim() }
$loc = Cdp 'location.href'
Check 'Pages loads iCloud' ($loc -like '*icloud.com*') $loc
Cdp "window.open('https://www.apple.com/legal/', '_blank'); 'ok'" | Out-Null
$hd = WaitWindow 'WacOSiCloudDocumento' 20
Check 'Apple popup opens as an app window' ($hd -ne [IntPtr]::Zero)
Sleep2 8
Shot '11-document'
Cdp "window.open('https://example.com/', '_blank'); 'ok'" | Out-Null
Sleep2 6
$count = 0; $c = [IntPtr]::Zero; while (($c = [W]::FindWindowEx([IntPtr]::Zero, $c, 'WacOSiCloudDocumento', [NullString]::Value)) -ne [IntPtr]::Zero) { $count++ }
Check 'outside popup does not open inside the app' ($count -eq 1) "windows=$count"
Check 'outside popup goes to the default browser' ($null -ne (Get-Process msedge, chrome, firefox -ErrorAction SilentlyContinue))
Cdp "location.href = 'https://example.org/'; 'ok'" | Out-Null
Sleep2 6
$loc = Cdp 'location.href'
Check 'main window never leaves Apple' ($loc -like '*apple.com*' -or $loc -like '*icloud.com*') $loc
# closing the main window keeps the document open, closing the last window quits
[void][W]::PostMessage($hp, 0x10, [IntPtr]::Zero, [IntPtr]::Zero); Sleep2 3
Check 'document survives closing the main window' ((-not $pages.HasExited) -and [W]::IsWindow($hd))
[void][W]::PostMessage($hd, 0x10, [IntPtr]::Zero, [IntPtr]::Zero); Sleep2 5
Check 'Pages exits after the last window' $pages.HasExited
Get-Process msedge -ErrorAction SilentlyContinue | Stop-Process -Force
# two iCloud apps at once share one profile
$m = Start-Process "$bin\WacOSMail.exe" -PassThru; $hm = WaitWindow 'WacOSMailJanela'; Sleep2 15
$n = Start-Process "$bin\WacOSNumbers.exe" -PassThru; $hn = WaitWindow 'WacOSNumbersJanela'; Sleep2 20
[void][W]::SetForegroundWindow($hn); Sleep2 1
Shot '12-numbers-over-mail'
[void][W]::PostMessage($hn, 0x10, [IntPtr]::Zero, [IntPtr]::Zero); Sleep2 4
[void][W]::SetForegroundWindow($hm); Sleep2 2
Shot '13-mail'
[void][W]::PostMessage($hm, 0x10, [IntPtr]::Zero, [IntPtr]::Zero); Sleep2 4
Check 'Mail and Numbers exit' ($m.HasExited -and $n.HasExited)

Write-Output "::notice title=checks::$($script:checks -join '%0A')"
