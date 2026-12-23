//! O som da gravação da tela pelo WASAPI: o que o computador está tocando (loopback da saída padrão) e o microfone
//! padrão, somados (mistura.rs). Os dois pedem ao Windows o mesmo formato, que ele converte.

use comum::windows::core::*;
use comum::windows::Win32::Media::Audio::*;
use comum::windows::Win32::System::Com::*;
use comum::windows::Win32::System::Performance::{QueryPerformanceCounter, QueryPerformanceFrequency};

use super::mistura::{posicao, quadro_de, Mistura, TAXA};

/// o instante de agora em unidades de 100 ns, no mesmo relógio dos pacotes do WASAPI
pub fn agora() -> i64 {
    let (mut c, mut f) = (0i64, 0i64);
    unsafe {
        let _ = QueryPerformanceCounter(&mut c);
        let _ = QueryPerformanceFrequency(&mut f);
    }
    (c as i128 * 10_000_000 / f.max(1) as i128) as i64
}

struct Fonte {
    cliente: IAudioClient,
    captura: IAudioCaptureClient,
    fim: Option<i64>,
}

impl Fonte {
    unsafe fn abrir(do_computador: bool) -> Result<Fonte> {
        let en: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
        let dev = en.GetDefaultAudioEndpoint(if do_computador { eRender } else { eCapture }, eConsole)?;
        let cliente: IAudioClient = dev.Activate(CLSCTX_ALL, None)?;
        let f = WAVEFORMATEX { wFormatTag: 1, nChannels: 2, nSamplesPerSec: TAXA, nAvgBytesPerSec: TAXA * 4, nBlockAlign: 4, wBitsPerSample: 16, cbSize: 0 };
        let mut flags = AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY;
        if do_computador {
            flags |= AUDCLNT_STREAMFLAGS_LOOPBACK;
        }
        // 2 s de folga: o codificador pode segurar a thread por um momento
        cliente.Initialize(AUDCLNT_SHAREMODE_SHARED, flags, 20_000_000, 0, &f, None)?;
        let captura: IAudioCaptureClient = cliente.GetService()?;
        cliente.Start()?;
        Ok(Fonte { cliente, captura, fim: None })
    }

    unsafe fn ler(&mut self, zero: i64, mistura: &mut Mistura) {
        while self.captura.GetNextPacketSize().is_ok_and(|n| n > 0) {
            let (mut d, mut n, mut flags, mut quando) = (std::ptr::null_mut::<u8>(), 0u32, 0u32, 0u64);
            if self.captura.GetBuffer(&mut d, &mut n, &mut flags, None, Some(&mut quando)).is_err() {
                return;
            }
            let sem_relogio = flags & AUDCLNT_BUFFERFLAGS_TIMESTAMP_ERROR.0 as u32 != 0;
            let relogio = if sem_relogio { self.fim.unwrap_or(0) } else { quadro_de(quando as i64 - zero) };
            let em = posicao(relogio, self.fim);
            if flags & AUDCLNT_BUFFERFLAGS_SILENT.0 as u32 == 0 && !d.is_null() {
                mistura.somar(em, std::slice::from_raw_parts(d as *const i16, n as usize * 2));
            }
            self.fim = Some(em + n as i64);
            let _ = self.captura.ReleaseBuffer(n);
        }
    }
}

impl Drop for Fonte {
    fn drop(&mut self) {
        unsafe {
            let _ = self.cliente.Stop();
        }
    }
}

pub struct Som {
    fontes: Vec<Fonte>,
    mistura: Mistura,
    /// faltou alguma das fontes pedidas
    pub faltou: bool,
}

impl Som {
    /// abre o que foi pedido; None se não sobrou fonte nenhuma. O COM já tem de estar iniciado na thread.
    pub unsafe fn abrir(computador: bool, microfone: bool) -> Option<Som> {
        let mut fontes = Vec::new();
        let mut faltou = false;
        for (quer, do_computador) in [(computador, true), (microfone, false)] {
            if quer {
                match Fonte::abrir(do_computador) {
                    Ok(f) => fontes.push(f),
                    Err(e) => {
                        eprintln!("gravar: som {e}");
                        faltou = true;
                    }
                }
            }
        }
        (!fontes.is_empty()).then(|| Som { fontes, mistura: Mistura::default(), faltou })
    }

    /// o som desde a última chamada até `t` (100 ns depois de `zero`), com o instante em que começa
    pub unsafe fn ate(&mut self, zero: i64, t: i64) -> Option<(i64, Vec<i16>)> {
        for f in &mut self.fontes {
            f.ler(zero, &mut self.mistura);
        }
        let ini = self.mistura.proximo();
        let v = self.mistura.tirar(quadro_de(t));
        (!v.is_empty()).then(|| (ini * 10_000_000 / TAXA as i64, v))
    }
}
