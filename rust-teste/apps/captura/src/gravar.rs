//! Gravar a tela: os quadros do monitor vêm pela Windows.Graphics.Capture e viram um MP4 (H.264) pelo Media
//! Foundation, a 30 quadros por segundo; o som do computador e o do microfone (som.rs) entram em AAC quando pedidos.
//! A gravação roda numa thread própria até `terminar`.

use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use comum::windows::core::*;
use comum::windows::Graphics::Capture::*;
use comum::windows::Graphics::DirectX::Direct3D11::IDirect3DDevice;
use comum::windows::Graphics::DirectX::DirectXPixelFormat;
use comum::windows::Win32::Foundation::*;
use comum::windows::Win32::Graphics::Direct3D::D3D_DRIVER_TYPE_HARDWARE;
use comum::windows::Win32::Graphics::Direct3D11::*;
use comum::windows::Win32::Graphics::Dxgi::IDXGIDevice;
use comum::windows::Win32::Graphics::Gdi::*;
use comum::windows::Win32::Media::MediaFoundation::*;
use comum::windows::Win32::System::Com::*;
use comum::windows::Win32::System::WinRT::Direct3D11::*;
use comum::windows::Win32::System::WinRT::Graphics::Capture::IGraphicsCaptureItemInterop;
use comum::windows::Win32::UI::WindowsAndMessaging::PostMessageW;
use comum::wz;

use super::mistura::TAXA;
use super::som::{self, Som};

/// o som sai com este atraso em relação ao vídeo, para os pacotes chegarem antes (100 ns)
const ATRASO_SOM: i64 = 2_000_000;

const FPS: u32 = 30;
/// o maior quadro que o codificador H.264 do Windows aceita; telas maiores são gravadas reduzidas
const MAX_W: i32 = 4096;
const MAX_H: i32 = 2304;
const MIN_LADO: i32 = 64;

/// por quanto dividir a largura e a altura para caber no codificador
fn reducao(w: i32, h: i32) -> i32 {
    let mut k = 1;
    while w / k > MAX_W || h / k > MAX_H {
        k += 1;
    }
    k
}
/// o recorte dentro do monitor, com pelo menos 64 px de lado
fn ajusta(r: RECT, w: i32, h: i32) -> RECT {
    let lado = |a: i32, b: i32, max: i32| {
        let (a, b) = (a.clamp(0, max), b.clamp(0, max));
        let b = b.max(a + MIN_LADO).min(max);
        (a.min(b - MIN_LADO).max(0), b)
    };
    let (l, r_) = lado(r.left, r.right, w);
    let (t, b) = lado(r.top, r.bottom, h);
    RECT { left: l, top: t, right: r_, bottom: b }
}
/// copia `src` (linhas de `passo` bytes) para `dst` de w x h, fazendo a média de blocos de k x k pixels
unsafe fn copiar(src: *const u8, passo: usize, dst: &mut [u8], w: usize, h: usize, k: usize) {
    if k == 1 {
        for y in 0..h {
            std::ptr::copy_nonoverlapping(src.add(y * passo), dst.as_mut_ptr().add(y * w * 4), w * 4);
        }
        return;
    }
    for y in 0..h {
        for x in 0..w {
            let mut s = [0u32; 4];
            for j in 0..k {
                let p = src.add((y * k + j) * passo + x * k * 4);
                for i in 0..k {
                    for c in 0..4 {
                        s[c] += *p.add(i * 4 + c) as u32;
                    }
                }
            }
            for c in 0..4 {
                dst[(y * w + x) * 4 + c] = (s[c] / (k * k) as u32) as u8;
            }
        }
    }
}

/// o que está na tela agora (GDI), reduzido por k. A captura só entrega quadro quando a tela muda, e há máquinas em
/// que nem o primeiro vem com a tela parada: a gravação começa com esta foto.
unsafe fn foto(monitor: HMONITOR, rc: RECT, dst: &mut [u8], w: usize, h: usize, k: usize) -> bool {
    let mut mi = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
    if !GetMonitorInfoW(monitor, &mut mi).as_bool() {
        return false;
    }
    let (cw, ch) = (rc.right - rc.left, rc.bottom - rc.top);
    let tela = GetDC(None);
    let mem = CreateCompatibleDC(tela);
    let bi = BITMAPINFO { bmiHeader: BITMAPINFOHEADER { biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32, biWidth: cw, biHeight: -ch, biPlanes: 1, biBitCount: 32, ..Default::default() }, ..Default::default() };
    let mut bits: *mut c_void = std::ptr::null_mut();
    let mut ok = false;
    if let Ok(bm) = CreateDIBSection(tela, &bi, DIB_RGB_COLORS, &mut bits, None, 0) {
        let antes = SelectObject(mem, bm);
        ok = BitBlt(mem, 0, 0, cw, ch, tela, mi.rcMonitor.left + rc.left, mi.rcMonitor.top + rc.top, SRCCOPY | CAPTUREBLT).is_ok();
        let _ = GdiFlush();
        if ok {
            copiar(bits as *const u8, cw as usize * 4, dst, w, h, k);
        }
        SelectObject(mem, antes);
        let _ = DeleteObject(bm);
    }
    let _ = DeleteDC(mem);
    ReleaseDC(None, tela);
    ok
}

/// o MP4 sendo escrito. O COM e o Media Foundation já têm de estar iniciados na thread.
struct Codificador {
    sw: IMFSinkWriter,
    stream: u32,
    som: Option<u32>,
}
impl Codificador {
    fn novo(caminho: &str, w: u32, h: u32, com_som: bool) -> Result<Codificador> {
        // o codificador da placa de vídeo recusa alguns tamanhos; o do Windows (software) aceita
        Codificador::abrir(caminho, w, h, true, com_som).or_else(|_| Codificador::abrir(caminho, w, h, false, com_som))
    }
    fn abrir(caminho: &str, w: u32, h: u32, placa: bool, com_som: bool) -> Result<Codificador> {
        unsafe {
            let mut at = None;
            MFCreateAttributes(&mut at, 2)?;
            let at = at.ok_or_else(|| Error::from(E_FAIL))?;
            at.SetUINT32(&MF_READWRITE_ENABLE_HARDWARE_TRANSFORMS, placa as u32)?;
            // o som vai um pouco atrás do vídeo: sem isto o gravador pode segurar o WriteSample
            at.SetUINT32(&MF_SINK_WRITER_DISABLE_THROTTLING, 1)?;
            let nome = wz(caminho);
            let sw = MFCreateSinkWriterFromURL(PCWSTR(nome.as_ptr()), None::<&IMFByteStream>, &at)?;
            let tipo = |formato: &GUID| -> Result<IMFMediaType> {
                let t = MFCreateMediaType()?;
                t.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
                t.SetGUID(&MF_MT_SUBTYPE, formato)?;
                t.SetUINT32(&MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive.0 as u32)?;
                t.SetUINT64(&MF_MT_FRAME_SIZE, (w as u64) << 32 | h as u64)?;
                t.SetUINT64(&MF_MT_FRAME_RATE, (FPS as u64) << 32 | 1)?;
                t.SetUINT64(&MF_MT_PIXEL_ASPECT_RATIO, 1u64 << 32 | 1)?;
                Ok(t)
            };
            let saida = tipo(&MFVideoFormat_H264)?;
            saida.SetUINT32(&MF_MT_AVG_BITRATE, (w as u64 * h as u64 * FPS as u64 / 8).clamp(2_000_000, 40_000_000) as u32)?;
            let stream = sw.AddStream(&saida)?;
            let entrada = tipo(&MFVideoFormat_RGB32)?;
            entrada.SetUINT32(&MF_MT_DEFAULT_STRIDE, w * 4)?; // positivo: a primeira linha é a de cima
            sw.SetInputMediaType(stream, &entrada, None::<&IMFAttributes>)?;
            let som = if com_som {
                let audio = |formato: &GUID, bytes: u32| -> Result<IMFMediaType> {
                    let t = MFCreateMediaType()?;
                    t.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Audio)?;
                    t.SetGUID(&MF_MT_SUBTYPE, formato)?;
                    t.SetUINT32(&MF_MT_AUDIO_BITS_PER_SAMPLE, 16)?;
                    t.SetUINT32(&MF_MT_AUDIO_SAMPLES_PER_SECOND, TAXA)?;
                    t.SetUINT32(&MF_MT_AUDIO_NUM_CHANNELS, 2)?;
                    t.SetUINT32(&MF_MT_AUDIO_AVG_BYTES_PER_SECOND, bytes)?;
                    Ok(t)
                };
                let s = sw.AddStream(&audio(&MFAudioFormat_AAC, 24_000)?)?;
                let pcm = audio(&MFAudioFormat_PCM, TAXA * 4)?;
                pcm.SetUINT32(&MF_MT_AUDIO_BLOCK_ALIGNMENT, 4)?;
                sw.SetInputMediaType(s, &pcm, None::<&IMFAttributes>)?;
                Some(s)
            } else {
                None
            };
            sw.BeginWriting()?;
            Ok(Codificador { sw, stream, som })
        }
    }
    /// um quadro BGRA no instante `t` (em unidades de 100 ns)
    fn quadro(&self, px: &[u8], t: i64) -> Result<()> {
        unsafe {
            let b = MFCreateMemoryBuffer(px.len() as u32)?;
            let mut p: *mut u8 = std::ptr::null_mut();
            b.Lock(&mut p, None, None)?;
            std::ptr::copy_nonoverlapping(px.as_ptr(), p, px.len());
            b.Unlock()?;
            b.SetCurrentLength(px.len() as u32)?;
            let s = MFCreateSample()?;
            s.AddBuffer(&b)?;
            s.SetSampleTime(t)?;
            s.SetSampleDuration(10_000_000 / FPS as i64)?;
            self.sw.WriteSample(self.stream, &s)
        }
    }
    /// amostras estéreo de 16 bits a partir do instante `t`
    fn audio(&self, px: &[i16], t: i64) -> Result<()> {
        let Some(fluxo) = self.som else { return Ok(()) };
        unsafe {
            let n = std::mem::size_of_val(px) as u32;
            let b = MFCreateMemoryBuffer(n)?;
            let mut p: *mut u8 = std::ptr::null_mut();
            b.Lock(&mut p, None, None)?;
            std::ptr::copy_nonoverlapping(px.as_ptr() as *const u8, p, n as usize);
            b.Unlock()?;
            b.SetCurrentLength(n)?;
            let s = MFCreateSample()?;
            s.AddBuffer(&b)?;
            s.SetSampleTime(t)?;
            s.SetSampleDuration(px.len() as i64 / 2 * 10_000_000 / TAXA as i64)?;
            self.sw.WriteSample(fluxo, &s)
        }
    }
    fn terminar(self) -> Result<()> {
        unsafe { self.sw.Finalize() }
    }
}

pub struct Pedido {
    pub monitor: isize,
    /// em pixels, a partir do canto do monitor
    pub recorte: RECT,
    pub caminho: String,
    /// gravar o que o computador toca
    pub som: bool,
    pub microfone: bool,
}
#[derive(Default)]
pub struct Resultado {
    pub caminho: String,
    pub ok: bool,
    /// pediram som e alguma fonte não abriu
    pub sem_som: bool,
    /// o último quadro (BGRA), para a miniatura
    pub px: Vec<u8>,
    pub w: i32,
    pub h: i32,
}
pub struct Gravador {
    parar: Arc<AtomicBool>,
    thread: std::thread::JoinHandle<Resultado>,
}
impl Gravador {
    /// para, fecha o arquivo e devolve o que saiu
    pub fn terminar(self) -> Resultado {
        self.parar.store(true, Ordering::SeqCst);
        self.thread.join().unwrap_or_default()
    }
}

/// começa a gravar; se a gravação parar sozinha (erro), `aviso` recebe `msg`
pub fn iniciar(p: Pedido, aviso: HWND, msg: u32) -> Gravador {
    let parar = Arc::new(AtomicBool::new(false));
    let p2 = parar.clone();
    let janela = aviso.0 as isize;
    let thread = std::thread::spawn(move || {
        let mut r = Resultado { caminho: p.caminho.clone(), ..Default::default() };
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            match MFStartup(MF_VERSION, MFSTARTUP_LITE) {
                Ok(()) => {
                    match gravar(&p, &p2, &mut r) {
                        Ok(()) => r.ok = true,
                        Err(e) => eprintln!("gravar: {e}"),
                    }
                    let _ = MFShutdown();
                }
                Err(e) => eprintln!("gravar: MFStartup {e}"),
            }
            CoUninitialize();
            if !p2.load(Ordering::SeqCst) {
                let _ = PostMessageW(HWND(janela as *mut c_void), msg, WPARAM(0), LPARAM(0));
            }
        }
        r
    });
    Gravador { parar, thread }
}

unsafe fn gravar(p: &Pedido, parar: &AtomicBool, res: &mut Resultado) -> Result<()> {
    let (mut dev, mut ctx) = (None, None);
    D3D11CreateDevice(None, D3D_DRIVER_TYPE_HARDWARE, HMODULE::default(), D3D11_CREATE_DEVICE_BGRA_SUPPORT, None, D3D11_SDK_VERSION, Some(&mut dev), None, Some(&mut ctx))?;
    let (dev, ctx): (ID3D11Device, ID3D11DeviceContext) = (dev.ok_or_else(|| Error::from(E_FAIL))?, ctx.ok_or_else(|| Error::from(E_FAIL))?);
    let dx: IDXGIDevice = dev.cast()?;
    let wdev: IDirect3DDevice = CreateDirect3D11DeviceFromDXGIDevice(&dx)?.cast()?;
    let interop = factory::<GraphicsCaptureItem, IGraphicsCaptureItemInterop>()?;
    let item: GraphicsCaptureItem = interop.CreateForMonitor(HMONITOR(p.monitor as *mut c_void))?;
    let tam = item.Size()?;
    let rc = ajusta(p.recorte, tam.Width, tam.Height);
    let (cw, ch) = (rc.right - rc.left, rc.bottom - rc.top);
    let k = reducao(cw, ch);
    // o H.264 quer lados pares
    let (w, h) = ((cw / k) & !1, (ch / k) & !1);
    let mut som = if p.som || p.microfone { Som::abrir(p.som, p.microfone) } else { None };
    res.sem_som = (p.som || p.microfone) && som.as_ref().is_none_or(|s| s.faltou);
    let cod = Codificador::novo(&p.caminho, w as u32, h as u32, som.is_some())?;
    let pool = Direct3D11CaptureFramePool::CreateFreeThreaded(&wdev, DirectXPixelFormat::B8G8R8A8UIntNormalized, 2, tam)?;
    let ses = pool.CreateCaptureSession(&item)?;
    let _ = ses.SetIsCursorCaptureEnabled(true); // como no Mac, o ponteiro aparece no vídeo
    let _ = ses.SetIsBorderRequired(false);
    ses.StartCapture()?;

    let desc = D3D11_TEXTURE2D_DESC {
        Width: cw as u32,
        Height: ch as u32,
        MipLevels: 1,
        ArraySize: 1,
        Format: comum::windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM,
        SampleDesc: comum::windows::Win32::Graphics::Dxgi::Common::DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
        Usage: D3D11_USAGE_STAGING,
        BindFlags: 0,
        CPUAccessFlags: D3D11_CPU_ACCESS_READ.0 as u32,
        MiscFlags: 0,
    };
    let mut stg = None;
    dev.CreateTexture2D(&desc, None, Some(&mut stg))?;
    let stg = stg.ok_or_else(|| Error::from(E_FAIL))?;
    let mut quadro = vec![0u8; (w * h * 4) as usize];
    // o instante zero do vídeo
    let mut primeiro = foto(HMONITOR(p.monitor as *mut c_void), rc, &mut quadro, w as usize, h as usize, k as usize).then(|| (Instant::now(), som::agora()));
    let mut ultimo = -1i64;
    let inicio = Instant::now();
    let passo = Duration::from_nanos(1_000_000_000 / FPS as u64);
    let mut n = 0u32;
    loop {
        let fim = parar.load(Ordering::SeqCst);
        let mut novo = None;
        while let Ok(f) = pool.TryGetNextFrame() {
            novo = Some(f);
        }
        if let Some(f) = novo {
            let access: IDirect3DDxgiInterfaceAccess = f.Surface()?.cast()?;
            let tex: ID3D11Texture2D = access.GetInterface()?;
            let mut d = D3D11_TEXTURE2D_DESC::default();
            tex.GetDesc(&mut d);
            // o monitor pode ter mudado de tamanho: só o que couber
            let caixa = D3D11_BOX { left: (rc.left as u32).min(d.Width), top: (rc.top as u32).min(d.Height), front: 0, right: (rc.right as u32).min(d.Width), bottom: (rc.bottom as u32).min(d.Height), back: 1 };
            if caixa.right > caixa.left && caixa.bottom > caixa.top {
                ctx.CopySubresourceRegion(&stg, 0, 0, 0, 0, &tex, 0, Some(&caixa));
                let mut m = D3D11_MAPPED_SUBRESOURCE::default();
                ctx.Map(&stg, 0, D3D11_MAP_READ, 0, Some(&mut m))?;
                copiar(m.pData as *const u8, m.RowPitch as usize, &mut quadro, w as usize, h as usize, k as usize);
                ctx.Unmap(&stg, 0);
                primeiro.get_or_insert_with(|| (Instant::now(), som::agora()));
            }
            let _ = f.Close();
        }
        match primeiro {
            // sem quadro novo (a tela não mudou), o último se repete
            Some((t0, zero)) => {
                let t = ((t0.elapsed().as_nanos() / 100) as i64).max(ultimo + 1);
                cod.quadro(&quadro, t)?;
                ultimo = t;
                // no fim vai o que falta até o último quadro
                let ate = if fim { t } else { t - ATRASO_SOM };
                if let Some((ini, amostras)) = som.as_mut().and_then(|s| s.ate(zero, ate)) {
                    cod.audio(&amostras, ini)?;
                }
            }
            None if inicio.elapsed() > Duration::from_secs(5) => return Err(E_FAIL.into()),
            None => {}
        }
        if fim && primeiro.is_some() {
            break;
        }
        if fim {
            return Err(E_ABORT.into());
        }
        n += 1;
        match (passo * n).checked_sub(inicio.elapsed()) {
            Some(falta) => std::thread::sleep(falta),
            // o codificador não acompanhou: pula quadros (o tempo de cada um continua certo)
            None => n = (inicio.elapsed().as_nanos() / passo.as_nanos()) as u32,
        }
    }
    let _ = ses.Close();
    let _ = pool.Close();
    cod.terminar()?;
    for p in quadro.chunks_exact_mut(4) {
        p[3] = 255;
    }
    (res.px, res.w, res.h) = (quadro, w, h);
    Ok(())
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn recorte_e_reducao() {
        assert_eq!(reducao(3840, 2160), 1);
        assert_eq!(reducao(5120, 2880), 2);
        assert_eq!(ajusta(RECT { left: 10, top: 20, right: 510, bottom: 320 }, 1920, 1080), RECT { left: 10, top: 20, right: 510, bottom: 320 });
        assert_eq!(ajusta(RECT { left: 1910, top: -5, right: 1915, bottom: 3 }, 1920, 1080), RECT { left: 1856, top: 0, right: 1920, bottom: 64 });
    }

    #[test]
    fn media_de_blocos() {
        let src: Vec<u8> = [[0u8; 4], [40; 4], [80; 4], [120; 4]].concat();
        let mut um = [0u8; 4];
        unsafe { copiar(src.as_ptr(), 8, &mut um, 1, 1, 2) };
        assert_eq!(um, [60; 4]);
    }

    /// o brilho (Y) dos pontos (x, y) do primeiro quadro do vídeo
    unsafe fn brilho(caminho: &str, pontos: &[(usize, usize)], w: usize) -> Result<Vec<u8>> {
        let nome = wz(caminho);
        let rd = MFCreateSourceReaderFromURL(PCWSTR(nome.as_ptr()), None::<&IMFAttributes>)?;
        let video = MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32;
        let t = MFCreateMediaType()?;
        t.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
        t.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_NV12)?;
        rd.SetCurrentMediaType(video, None, &t)?;
        for _ in 0..20 {
            let (mut flags, mut s) = (0u32, None);
            rd.ReadSample(video, 0, None, Some(&mut flags), None, Some(&mut s))?;
            let Some(s) = s else { continue };
            let b = s.ConvertToContiguousBuffer()?;
            let (mut p, mut n) = (std::ptr::null_mut::<u8>(), 0u32);
            b.Lock(&mut p, None, Some(&mut n))?;
            let v = pontos.iter().map(|&(x, y)| if y * w + x < n as usize { *p.add(y * w + x) } else { 0 }).collect();
            b.Unlock()?;
            return Ok(v);
        }
        Err(E_FAIL.into())
    }

    /// o codificador do Windows escreve um MP4 de verdade, e a primeira linha do quadro é a de cima
    #[test]
    fn escreve_um_mp4() {
        let caminho = std::env::temp_dir().join(format!("wacos-gravar-teste-{}.mp4", std::process::id()));
        let c = caminho.to_string_lossy().into_owned();
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            MFStartup(MF_VERSION, MFSTARTUP_LITE).expect("MFStartup");
            let cod = Codificador::novo(&c, 320, 240, true).expect("codificador");
            for i in 0..45u32 {
                // vermelho em cima, azul embaixo (BGRA), com um verde que muda para os quadros serem diferentes
                let px: Vec<u8> = (0..320 * 240).flat_map(|p| if p / 320 < 120 { [0, (i % 8) as u8, 255, 255] } else { [255, (i % 8) as u8, 0, 255] }).collect();
                cod.quadro(&px, i as i64 * 10_000_000 / 30).expect("quadro");
                // um tom de 440 Hz, 1/30 s por quadro
                let tom: Vec<i16> = (i * 1600..(i + 1) * 1600).flat_map(|n| [((n as f32 * 440.0 * std::f32::consts::TAU / 48_000.0).sin() * 8000.0) as i16; 2]).collect();
                cod.audio(&tom, i as i64 * 10_000_000 / 30).expect("som");
            }
            cod.terminar().expect("terminar");
            let nome = wz(&c);
            let rd = MFCreateSourceReaderFromURL(PCWSTR(nome.as_ptr()), None::<&IMFAttributes>).expect("abrir");
            let tipo = rd.GetNativeMediaType(MF_SOURCE_READER_FIRST_AUDIO_STREAM.0 as u32, 0).expect("o vídeo saiu sem a faixa de som");
            assert_eq!(tipo.GetGUID(&MF_MT_SUBTYPE).expect("formato"), MFAudioFormat_AAC);
            drop(rd);
            let y = brilho(&c, &[(160, 40), (160, 200)], 320).expect("ler o vídeo");
            assert!(y[0] > y[1] + 15, "de cabeça para baixo? brilho em cima {} e embaixo {}", y[0], y[1]);
            let _ = MFShutdown();
        }
        let v = std::fs::read(&caminho).expect("arquivo");
        let _ = std::fs::remove_file(&caminho);
        assert!(v.len() > 1000, "{} bytes", v.len());
        assert_eq!(&v[4..8], b"ftyp");
    }
}
