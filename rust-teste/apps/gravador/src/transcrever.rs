//! Transcrição pelo reconhecimento de fala do próprio Windows (System.Speech, sem internet), num PowerShell
//! escondido. Só a língua do reconhecedor do Windows, e bem menos exato que o do Mac.

use std::os::windows::process::CommandExt;
use std::path::Path;

const SCRIPT: &str = r#"
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Speech
[Console]::OutputEncoding = [Text.Encoding]::UTF8
$r = New-Object System.Speech.Recognition.SpeechRecognitionEngine
$r.LoadGrammar((New-Object System.Speech.Recognition.DictationGrammar))
$r.SetInputToWaveFile($env:WACOS_WAV)
$vazios = 0
while ($vazios -lt 3) {
  $x = $r.Recognize()
  if ($x) { $vazios = 0; Write-Output $x.Text } else { $vazios++ }
}
"#;

/// None: o Windows não tem reconhecimento de fala instalado (ou não conseguiu ler o arquivo)
pub fn transcrever(wav: &Path) -> Option<String> {
    let windows = std::env::var_os("SystemRoot")?;
    let shell = Path::new(&windows).join("System32\\WindowsPowerShell\\v1.0\\powershell.exe");
    let o = std::process::Command::new(shell)
        .args(["-NoProfile", "-NonInteractive", "-Command", SCRIPT])
        // o caminho vai pelo ambiente: nenhum nome de arquivo vira código
        .env("WACOS_WAV", wav)
        .creation_flags(0x0800_0000) // CREATE_NO_WINDOW
        .output()
        .ok()?;
    o.status.success().then(|| String::from_utf8_lossy(&o.stdout).trim().to_string())
}
