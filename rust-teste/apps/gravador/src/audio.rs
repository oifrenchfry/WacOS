//! Gravar (waveIn, direto para o .wav, com o cabeçalho atualizado a cada segundo: uma queda não perde a gravação)
//! e tocar (waveOut, o arquivo todo na memória).

use std::io::{Seek, SeekFrom, Write};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::time::Duration;

use comum::windows::core::PSTR;
use comum::windows::Win32::Media::Audio::*;
use comum::windows::Win32::Media::{MMSYSERR_NOERROR, MMTIME, TIME_BYTES, TIME_SAMPLES};

use crate::wav::{self, Formato};

/// um pico a cada 50 ms
const PICOS_POR_SEGUNDO: usize = 20;

#[derive(Default)]
pub struct Estado {
    parar: AtomicBool,
    pub pausada: AtomicBool,
    pub bytes: AtomicU64,
    pub picos: Mutex<Vec<f32>>,
    /// o disco encheu ou o arquivo sumiu
    pub falhou: AtomicBool,
}

pub struct Gravacao {
    pub arquivo: PathBuf,
    pub estado: Arc<Estado>,
    linha: Option<std::thread::JoinHandle<()>>,
}

fn onda(f: Formato) -> WAVEFORMATEX {
    WAVEFORMATEX {
        wFormatTag: WAVE_FORMAT_PCM as u16,
        nChannels: f.canais,
        nSamplesPerSec: f.taxa,
        nAvgBytesPerSec: f.por_segundo() as u32,
        nBlockAlign: f.bloco() as u16,
        wBitsPerSample: 16,
        cbSize: 0,
    }
}

impl Gravacao {
    /// Err: o microfone não abriu (ou o arquivo não pôde ser criado)
    pub fn comecar(arquivo: PathBuf) -> Result<Gravacao, ()> {
        let estado = Arc::new(Estado::default());
        let (tx, rx) = mpsc::channel::<bool>();
        let (e, a) = (estado.clone(), arquivo.clone());
        let linha = std::thread::spawn(move || gravar(a, e, tx));
        if rx.recv() != Ok(true) {
            let _ = linha.join();
            return Err(());
        }
        Ok(Gravacao { arquivo, estado, linha: Some(linha) })
    }

    pub fn segundos(&self) -> f64 {
        Formato::GRAVACAO.segundos(self.estado.bytes.load(Ordering::SeqCst) as usize)
    }

    /// para e espera o arquivo ser fechado
    pub fn terminar(mut self) -> PathBuf {
        self.estado.parar.store(true, Ordering::SeqCst);
        if let Some(l) = self.linha.take() {
            let _ = l.join();
        }
        self.arquivo.clone()
    }
}

fn gravar(arquivo: PathBuf, estado: Arc<Estado>, pronto: mpsc::Sender<bool>) {
    const N: usize = 16;
    let f = Formato::GRAVACAO;
    let tam_buf = f.por_segundo() / PICOS_POR_SEGUNDO;
    let tam = std::mem::size_of::<WAVEHDR>() as u32;
    unsafe {
        let wf = onda(f);
        let mut wi = HWAVEIN::default();
        if waveInOpen(Some(&mut wi), WAVE_MAPPER, &wf, 0, 0, CALLBACK_NULL) != MMSYSERR_NOERROR {
            let _ = pronto.send(false);
            return;
        }
        let criado = std::fs::OpenOptions::new().write(true).create_new(true).open(&arquivo).and_then(|mut a| a.write_all(&wav::cabecalho(f, 0)).map(|_| a));
        let Ok(mut saida) = criado else {
            waveInClose(wi);
            let _ = pronto.send(false);
            return;
        };
        let mut mem: Vec<Vec<u8>> = (0..N).map(|_| vec![0u8; tam_buf]).collect();
        let mut hd: Vec<WAVEHDR> = (0..N).map(|_| WAVEHDR::default()).collect();
        for i in 0..N {
            hd[i].lpData = PSTR(mem[i].as_mut_ptr());
            hd[i].dwBufferLength = tam_buf as u32;
            waveInPrepareHeader(wi, &mut hd[i], tam);
            waveInAddBuffer(wi, &mut hd[i], tam);
        }
        if waveInStart(wi) != MMSYSERR_NOERROR {
            waveInReset(wi);
            for h in hd.iter_mut() {
                waveInUnprepareHeader(wi, h, tam);
            }
            waveInClose(wi);
            let _ = std::fs::remove_file(&arquivo);
            let _ = pronto.send(false);
            return;
        }
        let _ = pronto.send(true);

        let mut total = 0usize;
        let mut desde_cabecalho = 0usize;
        let mut idx = 0usize;
        let mut escrever = |dados: &[u8], saida: &mut std::fs::File| {
            if dados.is_empty() || estado.pausada.load(Ordering::SeqCst) {
                return;
            }
            if saida.write_all(dados).is_err() {
                estado.falhou.store(true, Ordering::SeqCst);
                return;
            }
            total += dados.len();
            desde_cabecalho += dados.len();
            estado.bytes.store(total as u64, Ordering::SeqCst);
            estado.picos.lock().unwrap_or_else(|e| e.into_inner()).push(wav::pico(dados));
            if desde_cabecalho >= f.por_segundo() {
                desde_cabecalho = 0;
                let _ = saida.seek(SeekFrom::Start(0)).and_then(|_| saida.write_all(&wav::cabecalho(f, total))).and_then(|_| saida.seek(SeekFrom::End(0)));
            }
        };
        while !estado.parar.load(Ordering::SeqCst) && !estado.falhou.load(Ordering::SeqCst) {
            // o driver escreve no cabeçalho por fora: leitura volátil
            let flags = std::ptr::addr_of!((*hd.as_ptr().add(idx)).dwFlags).read_volatile();
            if flags & WHDR_DONE == 0 {
                std::thread::sleep(Duration::from_millis(10));
                continue;
            }
            let n = (hd[idx].dwBytesRecorded as usize).min(tam_buf);
            escrever(&mem[idx][..n], &mut saida);
            hd[idx].dwFlags &= !WHDR_DONE;
            waveInAddBuffer(wi, &mut hd[idx], tam);
            idx = (idx + 1) % N;
        }
        waveInStop(wi);
        waveInReset(wi);
        // o que já tinha chegado nos buffers na fila, na ordem
        for k in 0..N {
            let i = (idx + k) % N;
            let n = (hd[i].dwBytesRecorded as usize).min(tam_buf);
            escrever(&mem[i][..n], &mut saida);
        }
        for h in hd.iter_mut() {
            waveInUnprepareHeader(wi, h, tam);
        }
        waveInClose(wi);
        let fim = saida.seek(SeekFrom::Start(0)).and_then(|_| saida.write_all(&wav::cabecalho(f, total))).and_then(|_| saida.flush());
        if fim.is_err() {
            estado.falhou.store(true, Ordering::SeqCst);
        }
    }
}

pub struct Tocador {
    h: HWAVEOUT,
    cab: Box<WAVEHDR>,
    /// precisa viver enquanto o driver toca
    pcm: Arc<Vec<u8>>,
    formato: Formato,
    inicio: usize,
    pub pausado: bool,
}

impl Tocador {
    pub fn tocar(pcm: Arc<Vec<u8>>, formato: Formato, de: usize) -> Option<Tocador> {
        let de = (de - de % formato.bloco()).min(pcm.len());
        if de >= pcm.len() {
            return None;
        }
        unsafe {
            let wf = onda(formato);
            let mut h = HWAVEOUT::default();
            if waveOutOpen(Some(&mut h), WAVE_MAPPER, &wf, 0, 0, CALLBACK_NULL) != MMSYSERR_NOERROR {
                return None;
            }
            let mut cab = Box::new(WAVEHDR::default());
            cab.lpData = PSTR(pcm.as_ptr().add(de) as *mut u8);
            cab.dwBufferLength = (pcm.len() - de).min(u32::MAX as usize) as u32;
            let tam = std::mem::size_of::<WAVEHDR>() as u32;
            if waveOutPrepareHeader(h, &mut *cab, tam) != MMSYSERR_NOERROR {
                waveOutClose(h);
                return None;
            }
            if waveOutWrite(h, &mut *cab, tam) != MMSYSERR_NOERROR {
                waveOutUnprepareHeader(h, &mut *cab, tam);
                waveOutClose(h);
                return None;
            }
            Some(Tocador { h, cab, pcm, formato, inicio: de, pausado: false })
        }
    }

    pub fn pausar(&mut self) {
        unsafe {
            if self.pausado {
                waveOutRestart(self.h);
            } else {
                waveOutPause(self.h);
            }
        }
        self.pausado = !self.pausado;
    }

    pub fn acabou(&self) -> bool {
        unsafe { std::ptr::addr_of!(self.cab.dwFlags).read_volatile() & WHDR_DONE != 0 }
    }

    /// o byte do arquivo que está tocando
    pub fn posicao(&self) -> usize {
        let mut t = MMTIME { wType: TIME_BYTES, ..Default::default() };
        unsafe {
            if waveOutGetPosition(self.h, &mut t, std::mem::size_of::<MMTIME>() as u32) != MMSYSERR_NOERROR {
                return self.inicio;
            }
            let b = if t.wType == TIME_BYTES {
                t.u.cb as usize
            } else if t.wType == TIME_SAMPLES {
                t.u.sample as usize * self.formato.bloco()
            } else {
                0
            };
            (self.inicio + b).min(self.pcm.len())
        }
    }
}

impl Drop for Tocador {
    fn drop(&mut self) {
        unsafe {
            waveOutReset(self.h);
            waveOutUnprepareHeader(self.h, &mut *self.cab, std::mem::size_of::<WAVEHDR>() as u32);
            waveOutClose(self.h);
        }
    }
}
