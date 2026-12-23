//! Arquivo > Nova Gravação de Vídeo (Ctrl+Alt+N) e Nova Gravação de Áudio (Ctrl+Alt+Shift+N), como no QuickTime do
//! Mac: uma janela com a câmera (ou o medidor do microfone) e o botão vermelho. Ao parar, o arquivo vai para Vídeos
//! (ou Músicas) e abre no próprio player. A câmera e o microfone são os do Photo Booth (camera.rs).

use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::Arc;

use comum::app2d::*;
use comum::windows::core::*;
use comum::windows::Win32::Foundation::*;
use comum::windows::Win32::Graphics::Dwm::DwmSetWindowAttribute;
use comum::windows::Win32::Graphics::Dwm::DWMWINDOWATTRIBUTE;
use comum::windows::Win32::Graphics::Gdi::*;
use comum::windows::Win32::Media::MediaFoundation::*;
use comum::windows::Win32::System::Com::*;
use comum::windows::Win32::System::LibraryLoader::GetModuleHandleW;
use comum::windows::Win32::UI::HiDpi::*;
use comum::windows::Win32::UI::Input::KeyboardAndMouse::*;
use comum::windows::Win32::UI::Shell::*;
use comum::windows::Win32::UI::WindowsAndMessaging::*;
use comum::*;

use crate::camera::{self, Camera, Estado};

const WM_AUDIO_FIM: u32 = WM_APP + 40;
const BARRA: f32 = 84.0;

struct G {
    video: bool,
    camera: Option<Camera>,
    estado: Estado,
    /// o instante em que a gravação começou (None = parado)
    desde: Option<std::time::Instant>,
    fechando: bool,
    audio: Option<Audio>,
    /// os últimos níveis do microfone, 0..1 (o desenho das barras)
    niveis: Vec<f32>,
}
static G_: Global<Option<G>> = Global::new(None);
fn g() -> &'static mut G {
    G_.get().as_mut().unwrap()
}

/// a gravação de áudio numa thread: lê o microfone em PCM e grava AAC
struct Audio {
    parar: Arc<AtomicBool>,
    nivel: Arc<AtomicU32>,
}

/// o M4A (AAC 128 kbit/s) alimentado com PCM de 16 bits
pub struct M4a {
    sw: IMFSinkWriter,
    fluxo: u32,
    taxa: u32,
    bloco: u32,
    escritos: u64,
}

impl M4a {
    pub unsafe fn criar(caminho: &str, taxa: u32, canais: u32) -> Result<M4a> {
        let p = wz(caminho);
        let sw = MFCreateSinkWriterFromURL(pc(&p), None, None)?;
        let tipo = |sub: &GUID, bytes: u32| -> Result<IMFMediaType> {
            let t = MFCreateMediaType()?;
            t.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Audio)?;
            t.SetGUID(&MF_MT_SUBTYPE, sub)?;
            t.SetUINT32(&MF_MT_AUDIO_BITS_PER_SAMPLE, 16)?;
            t.SetUINT32(&MF_MT_AUDIO_SAMPLES_PER_SECOND, taxa)?;
            t.SetUINT32(&MF_MT_AUDIO_NUM_CHANNELS, canais)?;
            t.SetUINT32(&MF_MT_AUDIO_AVG_BYTES_PER_SECOND, bytes)?;
            Ok(t)
        };
        let fluxo = sw.AddStream(&tipo(&MFAudioFormat_AAC, 16_000)?)?;
        let entrada = tipo(&MFAudioFormat_PCM, taxa * canais * 2)?;
        entrada.SetUINT32(&MF_MT_AUDIO_BLOCK_ALIGNMENT, canais * 2)?;
        sw.SetInputMediaType(fluxo, &entrada, None)?;
        sw.BeginWriting()?;
        Ok(M4a { sw, fluxo, taxa, bloco: canais * 2, escritos: 0 })
    }
    /// grava a amostra (com o tempo contado pelas amostras já escritas)
    pub unsafe fn escrever(&mut self, s: &IMFSample) -> Result<()> {
        let n = s.GetTotalLength()? as u64 / self.bloco.max(1) as u64;
        let taxa = self.taxa.max(1) as u64;
        s.SetSampleTime((self.escritos * 10_000_000 / taxa) as i64)?;
        s.SetSampleDuration((n * 10_000_000 / taxa) as i64)?;
        self.escritos += n;
        self.sw.WriteSample(self.fluxo, s)
    }
    pub unsafe fn fechar(self) -> Result<()> {
        if self.escritos == 0 {
            return Err(Error::from(E_FAIL));
        }
        self.sw.Finalize()
    }
}

/// o maior valor absoluto da amostra PCM de 16 bits, 0..1
unsafe fn pico(s: &IMFSample) -> f32 {
    let Ok(buf) = s.ConvertToContiguousBuffer() else { return 0.0 };
    let (mut p, mut n) = (std::ptr::null_mut::<u8>(), 0u32);
    if buf.Lock(&mut p, None, Some(&mut n)).is_err() {
        return 0.0;
    }
    let dados = std::slice::from_raw_parts(p, n as usize);
    let m = dados.chunks_exact(2).map(|c| i16::from_le_bytes([c[0], c[1]]).unsigned_abs()).max().unwrap_or(0);
    let _ = buf.Unlock();
    m as f32 / 32768.0
}

fn gravar_audio(janela: HWND, caminho: String) -> Audio {
    let parar = Arc::new(AtomicBool::new(false));
    let nivel = Arc::new(AtomicU32::new(0));
    let (p2, n2, h) = (parar.clone(), nivel.clone(), janela.0 as usize);
    std::thread::spawn(move || unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let ok = (|| -> Option<()> {
            let (rd, fonte, taxa, canais) = camera::leitor_audio()?;
            let fim = (|| -> Option<()> {
                let mut m4a = M4a::criar(&caminho, taxa, canais).ok()?;
                let fa = MF_SOURCE_READER_FIRST_AUDIO_STREAM.0 as u32;
                while !p2.load(Ordering::SeqCst) {
                    let mut flags = 0u32;
                    let mut s: Option<IMFSample> = None;
                    if rd.ReadSample(fa, 0, None, Some(&mut flags), None, Some(&mut s)).is_err() || flags & (MF_SOURCE_READERF_ERROR.0 as u32 | MF_SOURCE_READERF_ENDOFSTREAM.0 as u32) != 0 {
                        break;
                    }
                    let Some(s) = s else { continue };
                    n2.store(pico(&s).to_bits(), Ordering::SeqCst);
                    m4a.escrever(&s).ok()?;
                }
                m4a.fechar().ok()
            })();
            let _ = fonte.Shutdown();
            fim
        })()
        .is_some();
        if !ok {
            let _ = std::fs::remove_file(&caminho);
        }
        let p = Box::into_raw(Box::new(caminho));
        if PostMessageW(HWND(h as *mut _), WM_AUDIO_FIM, WPARAM(ok as usize), LPARAM(p as isize)).is_err() {
            drop(Box::from_raw(p));
        }
    });
    Audio { parar, nivel }
}

/// "Gravação de Vídeo 2026-12-23 14.32.05.mp4" em Vídeos (ou Músicas), sem passar por cima de outra
fn novo_arquivo(video: bool) -> String {
    let id = if video { FOLDERID_Videos } else { FOLDERID_Music };
    let dir = unsafe {
        SHGetKnownFolderPath(&id, KNOWN_FOLDER_FLAG(0), None)
            .map(|p| {
                let s = from_pcwstr(PCWSTR(p.0));
                CoTaskMemFree(Some(p.0 as *const _));
                s
            })
            .unwrap_or_default()
    };
    let st = unsafe { comum::windows::Win32::System::SystemInformation::GetLocalTime() };
    let base = format!("{} {:04}-{:02}-{:02} {:02}.{:02}.{:02}", tr(if video { "Gravação de Vídeo" } else { "Gravação de Áudio" }), st.wYear, st.wMonth, st.wDay, st.wHour, st.wMinute, st.wSecond);
    let ext = if video { "mp4" } else { "m4a" };
    let dir = std::path::PathBuf::from(dir);
    let _ = std::fs::create_dir_all(&dir);
    let mut p = dir.join(format!("{base}.{ext}"));
    let mut k = 2;
    while p.exists() && k < 1000 {
        p = dir.join(format!("{base} {k}.{ext}"));
        k += 1;
    }
    p.to_string_lossy().into_owned()
}

fn abrir_no_player(caminho: &str) {
    shell_open(&exe_dir().join("WacOSQuickTime.exe").to_string_lossy(), Some(&format!("\"{caminho}\"")));
}

fn gravando() -> bool {
    g().desde.is_some()
}

fn alternar(h: HWND) {
    if gravando() {
        parar();
    } else if g().video {
        if g().estado != Estado::Pronta {
            return;
        }
        let c = novo_arquivo(true);
        if let Some(cam) = &g().camera {
            cam.gravar(&c, true);
            g().desde = Some(std::time::Instant::now());
        }
    } else if g().audio.is_none() {
        g().audio = Some(gravar_audio(h, novo_arquivo(false)));
        g().desde = Some(std::time::Instant::now());
    }
    unsafe {
        let _ = InvalidateRect(h, None, FALSE);
    }
}

fn parar() {
    g().desde = None;
    if let Some(cam) = &g().camera {
        cam.parar_gravacao();
    }
    if let Some(a) = &g().audio {
        a.parar.store(true, Ordering::SeqCst);
    }
}

/// o centro e o raio do botão vermelho, em pixels
fn botao(cr: &RECT, s: f32) -> (i32, i32, i32) {
    (cr.right / 2, cr.bottom - (BARRA / 2.0 * s) as i32, (26.0 * s) as i32)
}

unsafe fn texto(dc: HDC, t: &str, mut r: RECT, cor: COLORREF, flags: DRAW_TEXT_FORMAT) {
    SetBkMode(dc, TRANSPARENT);
    SetTextColor(dc, cor);
    let mut v = w(t);
    let n = v.len().saturating_sub(1);
    DrawTextW(dc, &mut v[..n], &mut r, flags);
}

unsafe fn pintar(h: HWND) {
    let mut ps = PAINTSTRUCT::default();
    let tela = BeginPaint(h, &mut ps);
    let mut cr = RECT::default();
    let _ = GetClientRect(h, &mut cr);
    let s = GetDpiForWindow(h) as f32 / 96.0;
    // fora da tela e depois de uma vez, sem piscar
    let dc = CreateCompatibleDC(tela);
    let bmp = CreateCompatibleBitmap(tela, cr.right.max(1), cr.bottom.max(1));
    let antes = SelectObject(dc, bmp);
    FillRect(dc, &cr, HBRUSH(GetStockObject(BLACK_BRUSH).0));
    let area = RECT { left: 0, top: 0, right: cr.right, bottom: cr.bottom - (BARRA * s) as i32 };
    let fonte = CreateFontW(-(15.0 * s) as i32, 0, 0, 0, 500, 0, 0, 0, 1, 0, 0, 5, 0, w!("Segoe UI"));
    let fonte_antes = SelectObject(dc, fonte);
    if g().video {
        let quadro = g().camera.as_ref().map(|c| c.quadro.clone());
        let mut tem = false;
        if let Some(q) = quadro {
            let q = q.lock().unwrap_or_else(|e| e.into_inner());
            if g().estado == Estado::Pronta && q.w > 0 && q.h > 0 {
                let k = (area.right as f32 / q.w as f32).min(area.bottom as f32 / q.h as f32);
                let (dw, dh) = ((q.w as f32 * k) as i32, (q.h as f32 * k) as i32);
                let mut bi = BITMAPINFO::default();
                bi.bmiHeader = BITMAPINFOHEADER { biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32, biWidth: q.w as i32, biHeight: -(q.h as i32), biPlanes: 1, biBitCount: 32, ..Default::default() };
                SetStretchBltMode(dc, HALFTONE);
                // largura negativa: a imagem espelhada, como no Mac
                StretchDIBits(dc, (area.right + dw) / 2 - 1, (area.bottom - dh) / 2, -dw, dh, 0, 0, q.w as i32, q.h as i32, Some(q.px.as_ptr() as *const _), &bi, DIB_RGB_COLORS, SRCCOPY);
                tem = true;
            }
        }
        if !tem {
            let t = match g().estado {
                Estado::SemCamera => tr("Nenhuma câmera encontrada."),
                Estado::EmUso => tr("A câmera está em uso por outro app."),
                Estado::Negada => tr("O acesso à câmera está desligado nas Configurações do Windows (Privacidade e segurança > Câmera)."),
                Estado::Erro => tr("Não foi possível abrir a câmera."),
                _ => tr("Abrindo a câmera…"),
            };
            let meio = RECT { left: (30.0 * s) as i32, top: area.bottom / 2 - (20.0 * s) as i32, right: area.right - (30.0 * s) as i32, bottom: area.bottom };
            texto(dc, &t, meio, colorref(200, 200, 200), DT_CENTER | DT_WORDBREAK);
        }
    } else {
        // o medidor: uma barra para cada leitura recente do microfone
        let verde = CreateSolidBrush(colorref(52, 199, 89));
        let (n, passo) = (g().niveis.len(), (7.0 * s) as i32);
        let x0 = (area.right - n as i32 * passo) / 2;
        for (i, v) in g().niveis.iter().enumerate() {
            let alt = ((v.sqrt() * area.bottom as f32 * 0.7) as i32).max((3.0 * s) as i32);
            let x = x0 + i as i32 * passo;
            FillRect(dc, &RECT { left: x, top: (area.bottom - alt) / 2, right: x + (4.0 * s) as i32, bottom: (area.bottom + alt) / 2 }, verde);
        }
        let _ = DeleteObject(verde);
    }
    // o botão: anel branco com o disco vermelho (gravando, o quadrado de parar)
    let (cx, cy, r) = botao(&cr, s);
    let caneta = CreatePen(PS_SOLID, (3.0 * s) as i32, colorref(235, 235, 235));
    let cp = SelectObject(dc, caneta);
    let bp = SelectObject(dc, GetStockObject(NULL_BRUSH));
    let _ = Ellipse(dc, cx - r, cy - r, cx + r, cy + r);
    let vermelho = CreateSolidBrush(colorref(255, 59, 48));
    SelectObject(dc, vermelho);
    SelectObject(dc, GetStockObject(NULL_PEN));
    let d = r - (6.0 * s) as i32;
    if gravando() {
        let q = d * 2 / 3;
        let _ = RoundRect(dc, cx - q, cy - q, cx + q, cy + q, (8.0 * s) as i32, (8.0 * s) as i32);
    } else {
        let _ = Ellipse(dc, cx - d, cy - d, cx + d, cy + d);
    }
    SelectObject(dc, cp);
    SelectObject(dc, bp);
    let _ = DeleteObject(caneta);
    let _ = DeleteObject(vermelho);
    let t = g().desde.map(|d| d.elapsed().as_secs()).unwrap_or(0);
    texto(dc, &format!("{}:{:02}", t / 60, t % 60), RECT { left: cx + r + (20.0 * s) as i32, top: cy - r, right: cr.right, bottom: cy + r }, colorref(220, 220, 220), DT_LEFT | DT_VCENTER | DT_SINGLELINE);
    let _ = BitBlt(tela, 0, 0, cr.right, cr.bottom, dc, 0, 0, SRCCOPY);
    SelectObject(dc, fonte_antes);
    SelectObject(dc, antes);
    let _ = DeleteObject(fonte);
    let _ = DeleteObject(bmp);
    let _ = DeleteDC(dc);
    let _ = EndPaint(h, &ps);
}

fn terminou(h: HWND, ok: bool, caminho: &str) {
    g().audio = None;
    g().desde = None;
    if ok {
        abrir_no_player(caminho);
        unsafe {
            let _ = DestroyWindow(h);
        }
        return;
    }
    let msg = if g().video { "Não foi possível gravar o vídeo." } else { "Não foi possível gravar o áudio. Confira se há um microfone ligado e permitido nas Configurações do Windows." };
    message_box(&tr(msg), "QuickTime Player", MB_OK | MB_ICONERROR);
    unsafe {
        if g().fechando {
            let _ = DestroyWindow(h);
        } else {
            let _ = InvalidateRect(h, None, FALSE);
        }
    }
}

extern "system" fn proc_(h: HWND, m: u32, w_: WPARAM, l: LPARAM) -> LRESULT {
    unsafe {
        match m {
            WM_PAINT => pintar(h),
            WM_ERASEBKGND => return LRESULT(1),
            WM_SIZE => {
                let _ = InvalidateRect(h, None, FALSE);
            }
            camera::WM_QUADRO => {
                if let Some(c) = &g().camera {
                    c.pendente.store(false, Ordering::SeqCst);
                }
                let _ = InvalidateRect(h, None, FALSE);
            }
            camera::WM_ESTADO => {
                g().estado = Estado::de(w_.0);
                if g().estado != Estado::Pronta {
                    g().desde = None;
                }
                let _ = InvalidateRect(h, None, FALSE);
            }
            camera::WM_GRAVADO | WM_AUDIO_FIM => {
                let caminho = *Box::from_raw(l.0 as *mut String);
                terminou(h, w_.0 != 0, &caminho);
            }
            WM_TIMER => {
                if let Some(a) = &g().audio {
                    let v = f32::from_bits(a.nivel.load(Ordering::SeqCst));
                    g().niveis.remove(0);
                    g().niveis.push(v);
                }
                if gravando() {
                    let _ = InvalidateRect(h, None, FALSE);
                }
            }
            WM_LBUTTONDOWN => {
                let mut cr = RECT::default();
                let _ = GetClientRect(h, &mut cr);
                let (cx, cy, r) = botao(&cr, GetDpiForWindow(h) as f32 / 96.0);
                let (dx, dy) = (get_x_lparam(l) - cx, get_y_lparam(l) - cy);
                if dx * dx + dy * dy <= r * r {
                    alternar(h);
                }
            }
            WM_KEYDOWN => {
                let ctrl = key_down(VK_CONTROL.0);
                let k = w_.0 as u16;
                if k == VK_SPACE.0 || k == VK_RETURN.0 || (k == VK_ESCAPE.0 && gravando()) {
                    alternar(h);
                } else if ctrl && k == 'W' as u16 {
                    let _ = SendMessageW(h, WM_CLOSE, WPARAM(0), LPARAM(0));
                }
            }
            // fechar gravando: para, salva e só então fecha (abrindo o que foi gravado)
            WM_CLOSE => {
                if gravando() {
                    g().fechando = true;
                    parar();
                } else if g().audio.is_none() {
                    let _ = DestroyWindow(h);
                }
            }
            WM_DESTROY => {
                g().camera = None;
                camera::aguardar_gravacoes(20);
                PostQuitMessage(0);
            }
            _ => return DefWindowProcW(h, m, w_, l),
        }
        LRESULT(0)
    }
}

/// abre a janela de gravação (o processo inteiro é dela)
pub fn rodar(video: bool) {
    unsafe {
        let hi: HINSTANCE = GetModuleHandleW(None).unwrap_or_default().into();
        let classe = w!("QuickTimeGravacao");
        let wc = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            lpfnWndProc: Some(std::mem::transmute::<extern "system" fn(HWND, u32, WPARAM, LPARAM) -> LRESULT, unsafe extern "system" fn(HWND, u32, WPARAM, LPARAM) -> LRESULT>(proc_)),
            hInstance: hi,
            lpszClassName: classe,
            hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
            ..Default::default()
        };
        RegisterClassExW(&wc);
        *G_.get() = Some(G { video, camera: None, estado: Estado::Iniciando, desde: None, fechando: false, audio: None, niveis: vec![0.0; 56] });
        let k = GetDpiForSystem() as f32 / 96.0;
        let (ww, hh) = if video { ((760.0 * k) as i32, (540.0 * k) as i32) } else { ((480.0 * k) as i32, (260.0 * k) as i32) };
        let mut mi = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
        let mut c = POINT::default();
        let _ = GetCursorPos(&mut c);
        let _ = GetMonitorInfoW(MonitorFromPoint(c, MONITOR_DEFAULTTOPRIMARY), &mut mi);
        let titulo = wz(&tr(if video { "Gravação de Vídeo" } else { "Gravação de Áudio" }));
        let Ok(h) = CreateWindowExW(WINDOW_EX_STYLE(0), classe, pc(&titulo), WS_OVERLAPPEDWINDOW, mi.rcWork.left + (mi.rcWork.right - mi.rcWork.left - ww) / 2, mi.rcWork.top + (mi.rcWork.bottom - mi.rcWork.top - hh) / 2, ww, hh, None, None, hi, None) else { return };
        set_wnd(h);
        let d = BOOL(1);
        let _ = DwmSetWindowAttribute(h, DWMWINDOWATTRIBUTE(20), &d as *const _ as *const _, 4);
        if video {
            g().camera = Some(Camera::abrir("", h));
        }
        SetTimer(h, 1, 100, None);
        let _ = ShowWindow(h, SW_SHOWNORMAL);
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
}

fn set_wnd(h: HWND) {
    comum::app2d::s().wnd = h;
}
