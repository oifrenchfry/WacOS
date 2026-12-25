//! Pré-Visualização (src\preview\main.cpp): imagens (WIC, PSD) e PDF (Windows.Data.Pdf, páginas desenhadas numa
//! thread), como o app do Mac: marcar e tarjar, assinar, ajustar cor e tamanho, remover o fundo, organizar páginas,
//! exportar, informações, versões, apresentação. O que se vê está em desenho.rs e lateral.rs; os comandos, em
//! comandos.rs; o documento (abrir, desfazer, salvar), em doc.rs.
//! Teste: --foto saida.png [arquivo] desenha fora da tela (a janela não aparece); --marcar abre com a barra de
//! marcação; --buscar termo abre a busca.
#![windows_subsystem = "windows"]

mod busca;
mod comandos;
mod desenho;
mod doc;
mod edicao;
mod exif;
mod fundo;
mod gif;
mod imagem;
mod lateral;
mod leitor;
mod marca;
mod paginas;
mod painel;
mod pdfx;
mod psd;
mod render;
mod sistema;
mod texto;

use std::collections::{BTreeSet, VecDeque};
use std::ffi::c_void;
use std::rc::Rc;
use std::sync::atomic::{AtomicIsize, Ordering};
use std::sync::{Condvar, Mutex, OnceLock};

use comum::app2d::{self, d2d, dw, message_box, pick_file, screen_to_client, wheel_delta};
use comum::windows::core::*;
use comum::windows::Data::Pdf::*;
use comum::windows::Storage::Streams::InMemoryRandomAccessStream;
use comum::windows::Storage::StorageFile;
use comum::windows::Win32::Foundation::*;
use comum::windows::Win32::Graphics::Direct2D::Common::*;
use comum::windows::Win32::Graphics::Direct2D::*;
use comum::windows::Win32::Graphics::DirectWrite::*;
use comum::windows::Win32::Graphics::Dwm::*;
use comum::windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use comum::windows::Win32::Graphics::Gdi::*;
use comum::windows::Win32::Graphics::Imaging::*;
use comum::windows::Win32::Security::Cryptography::{BCryptGenRandom, BCRYPT_USE_SYSTEM_PREFERRED_RNG};
use comum::windows::Win32::System::Com::StructuredStorage::{IPropertyBag2, PROPBAG2};
use comum::windows::Win32::System::Com::*;
use comum::windows::Win32::System::DataExchange::*;
use comum::windows::Win32::System::LibraryLoader::GetModuleHandleW;
use comum::windows::Win32::System::Ole::OleInitialize;
use comum::windows::Win32::System::WinRT::CreateStreamOverRandomAccessStream;
use comum::windows::Win32::UI::Controls::WM_MOUSELEAVE;
use comum::windows::Win32::UI::HiDpi::*;
use comum::windows::Win32::UI::Input::KeyboardAndMouse::*;
use comum::windows::Win32::UI::Shell::*;
use comum::windows::Win32::UI::WindowsAndMessaging::*;
use comum::windows::UI::Color;
use comum::*;

use comandos::*;
use desenho::*;
use gif::*;

const WM_PV_INFO: u32 = WM_APP + 1;
const WM_PV_PAGE: u32 = WM_APP + 2;
const WM_PV_ASK: u32 = WM_APP + 3;
const WM_PV_TEXTO: u32 = WM_APP + 9;
const TOOLH: f32 = 52.0;
/// semaforos_direita=1: os três botões da janela ficam no canto direito da barra (a WacOSWindow.dll os desenha a 26,
/// 49 e 72 pt da borda). O que a barra tem encostado à direita recua esta faixa, para não ficar debaixo deles.
fn recuo_dir() -> f32 {
    if comum::semaforo::direita() {
        84.0
    } else {
        0.0
    }
}
const MB: f32 = 42.0;
const GAP: f32 = 18.0;
const MARGIN: f32 = 24.0;

const B_ROT: i32 = 0;
const B_OUT: i32 = 1;
const B_IN: i32 = 2;
const B_FIT: i32 = 3;
const B_PRINT: i32 = 4;
const B_MARK: i32 = 5;
const B_EXPORT: i32 = 6;
const B_SIDE: i32 = 7;
const B_COPY: i32 = 8;
const B_OCR: i32 = 9;
const B_FIND: i32 = 10;
const B_INFO: i32 = 11;
const B_MAIS: i32 = 12;
const B_COPIA_TUDO: i32 = 100;
const B_FECHA_TEXTO: i32 = 101;
/// aviso "Copiado": o timer apaga a marca
const T_COPIADO: usize = 9;
/// a apresentação passa sozinha
const T_SLIDE: usize = 13;

const T_PEN: i32 = 0;
const T_HILITE: i32 = 1;
const T_RECT: i32 = 2;
const T_OVAL: i32 = 3;
const T_ARROW: i32 = 4;
const T_TEXT: i32 = 5;
const T_SIGN: i32 = 6;
const T_CROP: i32 = 7;
const T_LINE: i32 = 8;
const T_NOTE: i32 = 9;
const T_REDACT: i32 = 10;
const T_WAND: i32 = 11;
/// destaque, sublinhado e riscado do texto
const T_DEST: i32 = 12;
const T_UNDER: i32 = 13;
const T_STRIKE: i32 = 14;
/// figura colada
const T_IMAGE: i32 = 15;

const COLORS: [Cor; 7] = [
    Cor { r: 0.0, g: 0.0, b: 0.0, a: 1.0 },
    Cor { r: 1.0, g: 0.23, b: 0.19, a: 1.0 },
    Cor { r: 1.0, g: 0.58, b: 0.0, a: 1.0 },
    Cor { r: 1.0, g: 0.8, b: 0.0, a: 1.0 },
    Cor { r: 0.2, g: 0.78, b: 0.35, a: 1.0 },
    Cor { r: 0.0, g: 0.48, b: 1.0, a: 1.0 },
    Cor { r: 1.0, g: 1.0, b: 1.0, a: 1.0 },
];

/// Ajustes > Cor em volta do documento
const TELAS: [(&str, Option<Cor>); 5] = [
    ("Automática", None),
    ("Branco", Some(Cor { r: 1.0, g: 1.0, b: 1.0, a: 1.0 })),
    ("Cinza Claro", Some(Cor { r: 0.75, g: 0.75, b: 0.76, a: 1.0 })),
    ("Cinza Escuro", Some(Cor { r: 0.25, g: 0.25, b: 0.26, a: 1.0 })),
    ("Preto", Some(Cor { r: 0.0, g: 0.0, b: 0.0, a: 1.0 })),
];

#[derive(Default)]
struct Page {
    w: f32,
    h: f32,
    bmp: Option<ID2D1Bitmap>,
    px: Vec<u8>,
    pw: u32,
    ph: u32,
    rendered_w: i32,
    pending: bool,
    /// a miniatura (pedida à parte, menor)
    mini: Option<ID2D1Bitmap>,
    mini_pedida: bool,
    /// o texto da página e onde está cada palavra (None: ainda não lido)
    palavras: Option<Vec<texto::Palavra>>,
    lendo: bool,
}
/// uma marca ainda não gravada no arquivo (medidas da página)
#[derive(Clone, Default)]
struct Ann {
    page: i32,
    tool: i32,
    col: Cor,
    pts: Vec<Ponto>,
    text: String,
    /// espessura
    w: f32,
    /// tamanho da letra
    size: f32,
    fig: Option<Rc<imagem::Img>>,
}
/// a área que a varinha marcou
struct Mascara {
    m: Vec<bool>,
    semente: (i32, i32),
    tol: i32,
    de: Ponto,
    bmp: Option<ID2D1Bitmap>,
}
struct Btn {
    glyph: u16,
    id: i32,
    r: RectF,
}
struct MBtn {
    kind: i32,
    arg: i32,
    r: RectF,
}

static JANELA: AtomicIsize = AtomicIsize::new(0);

struct App {
    hwnd: HWND,
    rt: Option<ID2D1RenderTarget>,
    hrt: Option<ID2D1HwndRenderTarget>,
    br: Option<ID2D1SolidColorBrush>,
    wic: IWICImagingFactory,
    foto: Option<String>,
    foto_bmp: Option<IWICBitmap>,
    foto_ticks: i32,
    buscar_foto: Option<String>,
    tf_title: IDWriteTextFormat,
    tf_sub: IDWriteTextFormat,
    tf_icon: IDWriteTextFormat,
    tf_empty: IDWriteTextFormat,
    tf_thumb: IDWriteTextFormat,
    tf_corpo: IDWriteTextFormat,
    round: Option<ID2D1StrokeStyle>,
    unified: bool,
    /// altura do que fica em cima do documento
    tb: f32,
    // o documento
    pages: Vec<Page>,
    path: String,
    error: String,
    pdf: bool,
    gen: i32,
    /// a imagem aberta, como está agora
    img: Rc<imagem::Img>,
    anns: Vec<Ann>,
    hist: doc::Historico,
    /// os links, para clicar
    links: Vec<pdfx::Ligacao>,
    /// vários arquivos na mesma janela
    colecao: bool,
    /// os arquivos por onde ← e → andam
    list: Vec<String>,
    prefs: sistema::Prefs,
    // a vista
    fit: bool,
    zoom: f32,
    sx: f32,
    sy: f32,
    /// a página na vista de uma página só
    pg: usize,
    drag: bool,
    drag_at: POINT,
    drag_sx: f32,
    drag_sy: f32,
    voltar: Vec<usize>,
    avancar: Vec<usize>,
    lupa: bool,
    mouse: Ponto,
    apresentando: bool,
    pausada: bool,
    /// como a janela estava antes da tela cheia
    tela_cheia: Option<(WINDOWPLACEMENT, i32)>,
    antes_cheia: bool,
    // barra de ferramentas e barra lateral
    hover_btn: i32,
    pressed: i32,
    btns: Vec<Btn>,
    proxy: RectF,
    pegando_titulo: Option<Ponto>,
    lat: lateral::Estado,
    thumb_scroll: f32,
    marcados: BTreeSet<usize>,
    painel: Option<painel::Painel>,
    /// a prévia de Ajustar Cor
    previa: Option<ID2D1Bitmap>,
    // marcação
    markup: bool,
    mbtns: Vec<MBtn>,
    drawing: bool,
    tool: i32,
    color: usize,
    traco: usize,
    corpo: usize,
    cur: Ann,
    /// a marca escolhida
    sel: Option<usize>,
    movendo: Option<marca::Movendo>,
    /// a área retangular escolhida (recortar, copiar)
    selecao: Option<(Ponto, Ponto)>,
    sel_pg: i32,
    selecionando_area: bool,
    mascara: Option<Mascara>,
    varinha_ativa: bool,
    link_apertado: Option<(usize, i32, i32)>,
    sign: Vec<Vec<Ponto>>,
    sign_capture: bool,
    sign_from: usize,
    text: HWND,
    text_old: isize,
    text_at: Ponto,
    text_page: i32,
    text_edit: Option<usize>,
    texto_cancelado: bool,
    text_font: HFONT,
    // texto reconhecido na imagem
    ocr: bool,
    copiado: bool,
    copiado_txt: bool,
    ocr_ok: bool,
    ocr_linhas: Vec<String>,
    ocr_scroll: f32,
    ocr_altura: f32,
    ocr_area: RectF,
    ocr_copiar: RectF,
    ocr_fechar: RectF,
    texto: busca::Estado,
}
static A: Global<Option<App>> = Global::new(None);
fn a() -> &'static mut App {
    A.get().as_mut().unwrap()
}

fn dark() -> bool {
    app2d::dark()
}
fn sc() -> f32 {
    if a().foto.is_some() {
        2.0
    } else {
        unsafe { GetDpiForWindow(a().hwnd) as f32 / 96.0 }
    }
}
fn client_px() -> (i32, i32) {
    if a().foto.is_some() {
        return (2000, 1400);
    }
    let mut r = RECT::default();
    unsafe {
        let _ = GetClientRect(a().hwnd, &mut r);
    }
    (r.right, r.bottom)
}
fn invalidate() {
    unsafe {
        let _ = InvalidateRect(a().hwnd, None, FALSE);
    }
}
fn bitmap_props() -> D2D1_BITMAP_PROPERTIES {
    D2D1_BITMAP_PROPERTIES { pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED }, dpiX: 96.0, dpiY: 96.0 }
}
fn make_bitmap(rt: &ID2D1RenderTarget, w_: u32, h: u32, px: &[u8]) -> Option<ID2D1Bitmap> {
    unsafe { rt.CreateBitmap(D2D_SIZE_U { width: w_, height: h }, Some(px.as_ptr() as *const c_void), w_ * 4, &bitmap_props()).ok() }
}

fn decode_stream(wic: &IWICImagingFactory, st: &IStream) -> Option<(u32, u32, Vec<u8>)> {
    unsafe {
        let dec = wic.CreateDecoderFromStream(st, std::ptr::null(), WICDecodeMetadataCacheOnDemand).ok()?;
        let fr = dec.GetFrame(0).ok()?;
        let cv = wic.CreateFormatConverter().ok()?;
        cv.Initialize(&fr, &GUID_WICPixelFormat32bppPBGRA, WICBitmapDitherTypeNone, None, 0.0, WICBitmapPaletteTypeCustom).ok()?;
        let (mut w_, mut h) = (0, 0);
        cv.GetSize(&mut w_, &mut h).ok()?;
        let mut px = vec![0u8; (w_ as usize).checked_mul(h as usize)?.checked_mul(4).filter(|&n| n <= 1 << 30)?];
        cv.CopyPixels(std::ptr::null(), w_ * 4, &mut px).ok()?;
        Some((w_, h, px))
    }
}

fn post_box<T>(m: u32, v: T) {
    let h = HWND(JANELA.load(Ordering::SeqCst) as *mut c_void);
    let p = Box::into_raw(Box::new(v));
    unsafe {
        if PostMessageW(h, m, WPARAM(0), LPARAM(p as isize)).is_err() {
            drop(Box::from_raw(p));
        }
    }
}

fn hit(r: &RectF, x: f32, y: f32) -> bool {
    x >= r.left && x < r.right && y >= r.top && y < r.bottom
}

fn aviso_copiado() {
    a().copiado = true;
    unsafe {
        SetTimer(a().hwnd, T_COPIADO, 1400, None);
    }
    invalidate();
}

fn ocupado(sim: bool) {
    unsafe {
        SetCursor(LoadCursorW(None, if sim { IDC_WAIT } else { IDC_ARROW }).unwrap_or_default());
    }
}

// ---- geometria
fn side_w() -> f32 {
    lateral::largura()
}
fn view_size() -> (f32, f32) {
    let (w_, h) = client_px();
    let s = sc();
    (w_ as f32 / s - side_w(), h as f32 / s - a().tb)
}
/// 0 rolagem contínua, 1 uma página, 2 duas páginas
fn vista() -> i32 {
    if a().apresentando {
        1
    } else if a().pdf {
        a().prefs.vista
    } else {
        0
    }
}
fn pagina_unica() -> usize {
    a().pg.min(a().pages.len().saturating_sub(1))
}
fn fit_zoom() -> f32 {
    if a().pages.is_empty() {
        return 1.0;
    }
    let (vw, vh) = view_size();
    let margem = if a().apresentando { 0.0 } else { MARGIN };
    let v = vista();
    if v == 1 || !a().pdf {
        let p = &a().pages[pagina_unica()];
        return ((vw - 2.0 * margem) / p.w.max(1.0)).min((vh - 2.0 * margem) / p.h.max(1.0)).max(0.01);
    }
    let max_w = a().pages.iter().map(|p| p.w).fold(1.0, f32::max);
    let colunas = if v == 2 && a().pages.len() > 1 { 2.0 } else { 1.0 };
    ((vw - 2.0 * MARGIN - (colunas - 1.0) * GAP) / (max_w * colunas)).max(0.05)
}
fn zoom() -> f32 {
    if a().fit {
        if a().pdf || a().apresentando {
            fit_zoom()
        } else {
            fit_zoom().min(1.0)
        }
    } else {
        a().zoom
    }
}
/// onde cada página à mostra fica no documento, e a largura e a altura totais
fn layout() -> (Vec<(RectF, usize)>, f32, f32) {
    let z = zoom();
    let n = a().pages.len();
    let v = vista();
    let mut linhas: Vec<Vec<usize>> = Vec::new();
    if n > 0 {
        match v {
            1 => linhas.push(vec![pagina_unica()]),
            2 => linhas.extend((0..n).collect::<Vec<_>>().chunks(2).map(<[usize]>::to_vec)),
            _ => linhas.extend((0..n).map(|i| vec![i])),
        }
    }
    let tam = |i: usize| (a().pages[i].w * z, a().pages[i].h * z);
    let larg = |l: &[usize]| l.iter().map(|&i| tam(i).0).sum::<f32>() + GAP * (l.len() as f32 - 1.0);
    let tw = linhas.iter().map(|l| larg(l)).fold(0.0, f32::max);
    let mut y = MARGIN;
    let mut out = Vec::new();
    for l in &linhas {
        let mut x = (tw - larg(l)) / 2.0;
        let mut alta = 0.0f32;
        for &i in l {
            let (w_, h) = tam(i);
            out.push((rf(x, y, x + w_, y + h), i));
            x += w_ + GAP;
            alta = alta.max(h);
        }
        y += alta + GAP;
    }
    let th = y - GAP + MARGIN;
    // uma página só fica no meio da altura
    let (_, vh) = view_size();
    if (v == 1 || !a().pdf) && th < vh {
        let d = (vh - th) / 2.0;
        for p in out.iter_mut() {
            p.0.top += d;
            p.0.bottom += d;
        }
    }
    (out, tw + 2.0 * MARGIN, th)
}
fn clamp_scroll() {
    let (_, tw, th) = layout();
    let (vw, vh) = view_size();
    let a = a();
    a.sx = a.sx.clamp(0.0, (tw - vw).max(0.0));
    a.sy = a.sy.clamp(0.0, (th - vh).max(0.0));
}
fn current_page() -> usize {
    if vista() == 1 {
        return pagina_unica();
    }
    let (pl, _, _) = layout();
    let (_, vh) = view_size();
    let mid = a().sy + vh / 3.0;
    pl.iter().find(|p| p.0.bottom + GAP >= mid).map(|p| p.1).unwrap_or(pl.last().map(|p| p.1).unwrap_or(0))
}
fn set_zoom(z: f32, anchor: Option<POINT>) {
    let old = zoom();
    let z = z.clamp(0.05, 16.0);
    let (vw, vh) = view_size();
    let s = sc();
    let (ax, ay) = match anchor {
        Some(p) => (p.x as f32 / s - side_w(), p.y as f32 / s - a().tb),
        None => (vw / 2.0, vh / 2.0),
    };
    let (cx, cy) = ((a().sx + ax) / old, (a().sy + ay) / old);
    a().fit = false;
    a().zoom = z;
    a().sx = cx * z - ax;
    a().sy = cy * z - ay;
    clamp_scroll();
    invalidate();
}
fn page_rect_of(p: &(RectF, usize), tw: f32, vw: f32) -> RectF {
    let off_x = if tw < vw { (vw - tw) / 2.0 } else { -a().sx } + side_w() + MARGIN;
    let off_y = a().tb - a().sy;
    rf(off_x + p.0.left, off_y + p.0.top, off_x + p.0.right, off_y + p.0.bottom)
}
/// None se a página não está à mostra
fn page_rect(idx: i32) -> Option<RectF> {
    if lateral::folha() {
        return None;
    }
    let (vw, _) = view_size();
    let (pl, tw, _) = layout();
    pl.iter().find(|p| p.1 as i32 == idx).map(|p| page_rect_of(p, tw, vw))
}
fn page_at(x: f32, y: f32) -> Option<(i32, Ponto)> {
    if lateral::folha() || x < side_w() {
        return None;
    }
    let z = zoom();
    let (vw, _) = view_size();
    let (pl, tw, _) = layout();
    pl.iter().find_map(|p| {
        let r = page_rect_of(p, tw, vw);
        in_rect(&r, x, y).then(|| (p.1 as i32, pt((x - r.left) / z, (y - r.top) / z)))
    })
}

fn scroll(dx: f32, dy: f32) {
    edicao::commit();
    // uma página por vez: passar do fim vai para a próxima
    if vista() == 1 && a().pdf && dy != 0.0 {
        let (_, _, th) = layout();
        let (_, vh) = view_size();
        let max = (th - vh).max(0.0);
        let i = pagina_unica();
        if dy > 0.0 && a().sy >= max - 0.5 && i + 1 < a().pages.len() {
            go_page(i as i32 + 1);
            return;
        }
        if dy < 0.0 && a().sy <= 0.5 && i > 0 {
            go_page(i as i32 - 1);
            a().sy = f32::MAX;
            clamp_scroll();
            return;
        }
    }
    a().sx += dx;
    a().sy += dy;
    clamp_scroll();
    invalidate();
}
fn go_page(i: i32) {
    let n = a().pages.len() as i32;
    if n == 0 {
        return;
    }
    let i = i.clamp(0, n - 1) as usize;
    a().pg = i;
    if vista() == 1 {
        a().sy = 0.0;
        a().sx = 0.0;
    } else {
        let (pl, _, _) = layout();
        if let Some(p) = pl.iter().find(|p| p.1 == i) {
            a().sy = p.0.top - MARGIN / 2.0;
        }
    }
    clamp_scroll();
    invalidate();
}
/// um pulo (link, índice, miniatura) que o Voltar desfaz
fn pular_para(i: i32) {
    let c = current_page();
    if i as usize != c {
        a().voltar.push(c);
        a().avancar.clear();
    }
    go_page(i);
}
fn voltar() {
    if let Some(p) = a().voltar.pop() {
        let c = current_page();
        a().avancar.push(c);
        go_page(p as i32);
    }
}
fn avancar() {
    if let Some(p) = a().avancar.pop() {
        let c = current_page();
        a().voltar.push(c);
        go_page(p as i32);
    }
}
fn set_vista(v: i32) {
    let c = current_page();
    a().prefs.vista = v.clamp(0, 2);
    sistema::prefs_gravar();
    a().pg = c;
    a().fit = true;
    a().sx = 0.0;
    a().sy = 0.0;
    go_page(c as i32);
}

fn altura_da_barra() -> f32 {
    if a().apresentando {
        0.0
    } else if a().markup {
        TOOLH + MB
    } else {
        TOOLH
    }
}

fn set_markup(on: bool) {
    if on == a().markup {
        return;
    }
    marca::commit_text();
    marca::end_sign_capture();
    a().markup = on;
    a().tb = altura_da_barra();
    a().sel = None;
    a().selecao = None;
    a().mascara = None;
    a().drawing = false;
    a().selecionando_area = false;
    if on {
        painel::fechar();
        busca::fechar();
        marca::load_sign();
        a().ocr = false;
    }
    clamp_scroll();
    invalidate();
}

// ---- tela cheia e apresentação
fn tela_cheia(sim: bool) {
    let h = a().hwnd;
    if a().foto.is_some() || sim == a().tela_cheia.is_some() {
        return;
    }
    unsafe {
        if sim {
            let mut wp = WINDOWPLACEMENT { length: std::mem::size_of::<WINDOWPLACEMENT>() as u32, ..Default::default() };
            let _ = GetWindowPlacement(h, &mut wp);
            let estilo = GetWindowLongW(h, GWL_STYLE);
            a().tela_cheia = Some((wp, estilo));
            let mut mi = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
            let _ = GetMonitorInfoW(MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST), &mut mi);
            let r = mi.rcMonitor;
            SetWindowLongW(h, GWL_STYLE, (estilo as u32 & !(WS_OVERLAPPEDWINDOW.0 | WS_MAXIMIZE.0)) as i32);
            let _ = SetWindowPos(h, HWND_TOP, r.left, r.top, r.right - r.left, r.bottom - r.top, SWP_FRAMECHANGED);
        } else if let Some((wp, estilo)) = a().tela_cheia.take() {
            SetWindowLongW(h, GWL_STYLE, estilo);
            let _ = SetWindowPlacement(h, &wp);
            let _ = SetWindowPos(h, None, 0, 0, 0, 0, SWP_FRAMECHANGED | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER);
        }
    }
    clamp_scroll();
    invalidate();
}

fn apresentar(sim: bool) {
    if sim == a().apresentando || a().pages.is_empty() {
        return;
    }
    let c = current_page();
    if sim {
        set_markup(false);
        painel::fechar();
        busca::fechar();
        a().ocr = false;
        a().lupa = false;
        a().antes_cheia = a().tela_cheia.is_some();
        a().apresentando = true;
        a().pausada = false;
        a().tb = 0.0;
        tela_cheia(true);
        unsafe {
            SetTimer(a().hwnd, T_SLIDE, 5000, None);
        }
    } else {
        a().apresentando = false;
        a().tb = altura_da_barra();
        unsafe {
            let _ = KillTimer(a().hwnd, T_SLIDE);
        }
        if !a().antes_cheia {
            tela_cheia(false);
        }
    }
    a().fit = true;
    a().pg = c;
    a().sx = 0.0;
    a().sy = 0.0;
    go_page(c as i32);
}

/// o próximo (ou o anterior) da apresentação, dando a volta
fn passar(dir: i32) {
    if a().pdf {
        let n = a().pages.len() as i32;
        go_page((pagina_unica() as i32 + dir).rem_euclid(n.max(1)));
    } else {
        neighbor(dir);
        a().fit = true;
    }
}

// ---- recursos
fn create_res() {
    if a().rt.is_some() {
        return;
    }
    unsafe {
        let (w_, h) = client_px();
        if a().foto.is_some() {
            let (fw, fh) = (2000u32, 1400u32);
            let Ok(bmp) = a().wic.CreateBitmap(fw, fh, &GUID_WICPixelFormat32bppPBGRA, WICBitmapCacheOnLoad) else { return };
            let props = D2D1_RENDER_TARGET_PROPERTIES {
                r#type: D2D1_RENDER_TARGET_TYPE_SOFTWARE,
                pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED },
                dpiX: 192.0,
                dpiY: 192.0,
                ..Default::default()
            };
            a().rt = d2d().CreateWicBitmapRenderTarget(&bmp, &props).ok();
            a().foto_bmp = Some(bmp);
        } else {
            let dpi = GetDpiForWindow(a().hwnd) as f32;
            let props = D2D1_RENDER_TARGET_PROPERTIES { dpiX: dpi, dpiY: dpi, ..Default::default() };
            let hp = D2D1_HWND_RENDER_TARGET_PROPERTIES { hwnd: a().hwnd, pixelSize: D2D_SIZE_U { width: w_ as u32, height: h as u32 }, presentOptions: D2D1_PRESENT_OPTIONS_NONE };
            if let Ok(r) = d2d().CreateHwndRenderTarget(&props, &hp) {
                a().rt = r.cast().ok();
                a().hrt = Some(r);
            }
        }
        if let Some(rt) = &a().rt {
            a().br = rt.CreateSolidColorBrush(&col(0.0, 0.0, 0.0, 1.0), None).ok();
        }
    }
}
/// a placa de vídeo recomeçou: os bitmaps são refeitos
fn drop_res() {
    for p in a().pages.iter_mut() {
        p.bmp = None;
        p.mini = None;
        p.mini_pedida = false;
        p.rendered_w = 0;
    }
    a().br = None;
    a().rt = None;
    a().hrt = None;
    a().previa = None;
    a().mascara = None;
    lateral::esquecer_bitmaps();
    marca::esquecer_bitmaps();
    create_res();
    if !a().pdf {
        if let Some(rt) = a().rt.clone() {
            let img = a().img.clone();
            if let Some(p) = a().pages.first_mut() {
                p.bmp = bitmap_da_imagem(&rt, &img);
            }
        }
    }
    invalidate();
}
/// mudou o "PDF escuro": as páginas já desenhadas são refeitas
fn refazer_bitmaps() {
    let Some(rt) = a().rt.clone() else { return };
    if !a().pdf {
        return;
    }
    for p in a().pages.iter_mut() {
        p.mini = None;
        p.mini_pedida = false;
        if !p.px.is_empty() {
            p.bmp = bitmap_pdf(&rt, p.pw, p.ph, &p.px);
        }
    }
    invalidate();
}

/// --foto: desenha até as páginas chegarem (ou 8 s), salva e fecha
fn foto_check() {
    a().foto_ticks += 1;
    paint();
    let a_ = a();
    let pronto = !a_.error.is_empty() || (!a_.pages.is_empty() && a_.pages.iter().all(|p| !p.pending) && (!a_.pdf || a_.pages.first().map(|p| p.bmp.is_some()).unwrap_or(false))) || (!a_.pdf && a_.path.is_empty());
    let lendo = a_.buscar_foto.is_some() || a_.pages.iter().any(|p| p.lendo);
    if (!pronto || lendo) && a_.foto_ticks < 27 {
        return;
    }
    paint();
    let p = a().foto.clone().unwrap();
    if let Some(b) = a().foto_bmp.clone() {
        println!("foto: {p} {:?}", app2d::salvar_png(&b, &p));
    }
    unsafe {
        let _ = DestroyWindow(a().hwnd);
    }
}

// ---- mouse

/// o link debaixo do ponteiro
fn link_em(x: f32, y: f32) -> Option<usize> {
    if a().markup || a().links.is_empty() || y <= a().tb {
        return None;
    }
    let (pg, at) = page_at(x, y)?;
    let p = a().pages.get(pg as usize)?;
    let (u, v) = (at.x / p.w, at.y / p.h);
    a().links.iter().position(|l| l.pagina == pg as usize && u >= l.area[0] && u <= l.area[2] && v >= l.area[1] && v <= l.area[3])
}

fn seguir_link(i: usize) {
    let Some(l) = a().links.get(i) else { return };
    match l.alvo.clone() {
        pdfx::Alvo::Pagina(p) => pular_para(p as i32),
        pdfx::Alvo::Endereco(u) => {
            // só a web e o e-mail: um PDF não abre programas
            let m = u.trim().to_lowercase();
            if m.starts_with("http://") || m.starts_with("https://") || m.starts_with("mailto:") {
                comum::util::shell_open(u.trim(), None);
            }
        }
    }
}

fn apertou_botao(id: i32, r: RectF) {
    a().pressed = id;
    invalidate();
    match id {
        B_SIDE => lateral::menu_de_modos_em(r),
        B_MAIS => menu_principal(r),
        B_ROT => comando(C_ROT_E),
        B_OUT => comando(C_ZOOM_MENOS),
        B_IN => comando(C_ZOOM_MAIS),
        B_FIT => comando(C_AJUSTAR),
        B_PRINT => comando(C_IMPRIMIR),
        B_MARK => comando(C_MARCAR),
        B_EXPORT => comando(C_EXPORTAR),
        B_COPY => comando(if busca::selecionado() || a().selecao.is_some() || a().mascara.is_some() { C_COPIAR } else { C_COPIAR_PAGINA }),
        B_OCR => comando(C_OCR),
        B_FIND => {
            if a().pages.is_empty() {
                return;
            }
            busca::alternar()
        }
        B_INFO => comando(C_INFO),
        _ => {}
    }
}

fn botao_da_marcacao(kind: i32, arg: i32) {
    marca::commit_text();
    match kind {
        0 => {
            if a().tool == T_SIGN && arg != T_SIGN {
                marca::end_sign_capture();
            }
            a().tool = arg;
            if arg != T_CROP {
                a().selecao = None;
            }
            if arg != T_WAND {
                a().mascara = None;
            }
            // o marca-texto com um texto já escolhido destaca o texto
            if arg == T_HILITE && marca::destacar(T_DEST) {
                a().tool = T_HILITE;
            }
        }
        1 => {
            a().color = arg as usize;
            marca::mudar_escolhida(|an| an.col = COLORS[arg as usize]);
        }
        2 => doc::desfazer(),
        3 => set_markup(false),
        4 => doc::refazer(),
        5 => {
            a().traco = (a().traco + 1) % marca::TRACOS.len();
            let t = marca::TRACOS[a().traco] * marca::escala();
            marca::mudar_escolhida(|an| an.w = t);
        }
        6 => {
            a().corpo = (a().corpo + 1) % marca::CORPOS.len();
            let c = marca::CORPOS[a().corpo] * marca::escala();
            marca::mudar_escolhida(|an| an.size = c);
        }
        _ => comando(arg),
    }
    invalidate();
}

fn mouse_apertou(h: HWND, x: f32, y: f32, px: i32, py: i32) {
    unsafe {
        let _ = SetFocus(h);
    }
    if a().apresentando {
        passar(1);
        return;
    }
    if a().ocr {
        let (area, cp, fx) = (a().ocr_area, a().ocr_copiar, a().ocr_fechar);
        if hit(&cp, x, y) {
            a().pressed = B_COPIA_TUDO;
            if a().ocr_ok && !a().ocr_linhas.is_empty() {
                let t = a().ocr_linhas.join("\r\n");
                if comum::util::clipboard_set_text(a().hwnd, &t) {
                    a().copiado_txt = true;
                    unsafe {
                        SetTimer(h, T_COPIADO, 1400, None);
                    }
                }
            }
        } else if hit(&fx, x, y) {
            a().pressed = B_FECHA_TEXTO;
            a().ocr = false;
        } else if !hit(&area, x, y) {
            a().ocr = false;
        }
        invalidate();
        return;
    }
    if painel::clique(x, y) {
        return;
    }
    if let Some((id, r)) = a().btns.iter().find(|b| hit(&b.r, x, y)).map(|b| (b.id, b.r)) {
        apertou_botao(id, r);
        return;
    }
    if hit(&a().proxy, x, y) {
        a().pegando_titulo = Some(pt(x, y));
        unsafe {
            SetCapture(h);
        }
        return;
    }
    if let Some((kind, arg)) = a().mbtns.iter().find(|b| hit(&b.r, x, y)).map(|b| (b.kind, b.arg)) {
        botao_da_marcacao(kind, arg);
        return;
    }
    let shift = app2d::key_down(VK_SHIFT.0);
    if busca::clique(x, y, shift) {
        return;
    }
    if lateral::apertou(x, y, app2d::key_down(VK_CONTROL.0), shift) {
        return;
    }
    if y <= a().tb {
        return;
    }
    if a().markup {
        marca::apertou(x, y);
        if a().drawing || a().movendo.is_some() || a().varinha_ativa || a().selecionando_area {
            unsafe {
                SetCapture(h);
            }
        }
        invalidate();
        return;
    }
    if edicao::clique(x, y) {
        return;
    }
    a().link_apertado = link_em(x, y).map(|i| (i, px, py));
    if busca::apertou(x, y, shift) {
        unsafe {
            SetCapture(h);
        }
        return;
    }
    a().drag = true;
    a().drag_at = POINT { x: px, y: py };
    a().drag_sx = a().sx;
    a().drag_sy = a().sy;
    unsafe {
        SetCapture(h);
    }
}

fn mouse_moveu(h: HWND, x: f32, y: f32, px: i32, py: i32) {
    a().mouse = pt(x, y);
    if a().lupa {
        invalidate();
    }
    if let Some(p) = a().pegando_titulo {
        if (x - p.x).hypot(y - p.y) > 6.0 {
            a().pegando_titulo = None;
            unsafe {
                let _ = ReleaseCapture();
            }
            arrastar_documento();
        }
        return;
    }
    if painel::arrastou(x) || lateral::moveu(x, y) || marca::arrastou(x, y) {
        return;
    }
    if a().texto.selecionando {
        busca::arrastou(x, y);
        return;
    }
    busca::passou(x, y);
    if a().drag {
        let s = sc();
        a().sx = a().drag_sx - (px - a().drag_at.x) as f32 / s;
        a().sy = a().drag_sy - (py - a().drag_at.y) as f32 / s;
        clamp_scroll();
        invalidate();
        return;
    }
    let hv = a().btns.iter().position(|b| hit(&b.r, x, y)).map(|i| i as i32).unwrap_or(-1);
    if hv != a().hover_btn {
        a().hover_btn = hv;
        invalidate();
    }
    let mut t = TRACKMOUSEEVENT { cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: h, dwHoverTime: 0 };
    unsafe {
        let _ = TrackMouseEvent(&mut t);
    }
}

fn mouse_soltou(x: f32, y: f32, px: i32, py: i32) {
    let soltar = || unsafe {
        let _ = ReleaseCapture();
    };
    if a().pegando_titulo.take().is_some() {
        soltar();
    }
    painel::soltou();
    if lateral::soltou() {
        return;
    }
    marca::soltou();
    if a().texto.selecionando {
        busca::soltou();
    }
    a().drag = false;
    soltar();
    if let Some((i, x0, y0)) = a().link_apertado.take() {
        if (px - x0).abs() < 4 && (py - y0).abs() < 4 && link_em(x, y) == Some(i) {
            busca::limpar_selecao();
            seguir_link(i);
        }
    }
    if a().pressed != -1 {
        a().pressed = -1;
    }
    invalidate();
}

fn botao_direito(x: f32, y: f32, px: i32, py: i32) {
    if a().apresentando {
        passar(-1);
        return;
    }
    if lateral::menu(x, y, px, py) || y <= a().tb {
        return;
    }
    // assinatura: botão direito desenha outra
    if a().markup && a().tool == T_SIGN {
        a().sign.clear();
        a().sign_capture = false;
        invalidate();
        return;
    }
    if a().markup {
        if let Some(i) = page_at(x, y).and_then(|(pg, at)| marca::em(pg, at)) {
            a().sel = Some(i);
            invalidate();
            let mut p = POINT { x: px, y: py };
            unsafe {
                let _ = ClientToScreen(a().hwnd, &mut p);
            }
            let itens = [comum::ctxmenu::Item::new(tr("Apagar"), 1).shortcut("Delete")];
            if comum::ctxmenu::show_items(a().hwnd, p, &itens) == 1 {
                marca::apagar_escolhida();
            }
            return;
        }
    }
    if busca::selecionado() {
        busca::menu(px, py);
        return;
    }
    // sem seleção de texto, o clique direito na página tem os mesmos comandos da miniatura (sem a barra lateral, é
    // por aqui que se gira, move e apaga)
    match page_at(x, y) {
        Some((pg, _)) if a().pdf => edicao::menu_pagina(pg as usize, px, py),
        _ if !a().pdf && !a().pages.is_empty() => menu_imagem(px, py),
        _ => {}
    }
}

/// arrasta o documento aberto (o ícone ao lado do título)
fn arrastar_documento() {
    marca::commit_text();
    let mut caminho = a().path.clone();
    if doc::sujo() {
        // leva o que está na tela
        let t = sistema::temporario(&sistema::file_name(&caminho));
        let t_ = t.to_string_lossy().into_owned();
        let ok = if a().pdf {
            doc::gravar_pdf(&t_, None, false).is_ok()
        } else {
            sistema::Formato::da_extensao(&sistema::ext_of(&caminho))
                .and_then(|f| doc::achatar().and_then(|i| sistema::codificar(&i, f, 0.92, None)))
                .is_some_and(|b| std::fs::write(&t, b).is_ok())
        };
        if ok {
            caminho = t_;
        }
    }
    sistema::arrastar(&[caminho]);
}

// ---- teclado

/// true = tratada
fn tecla(h: HWND, k: u16) -> bool {
    let (ctrl, shift, alt) = (app2d::key_down(VK_CONTROL.0), app2d::key_down(VK_SHIFT.0), app2d::key_down(VK_MENU.0));
    if a().apresentando {
        match VIRTUAL_KEY(k) {
            VK_ESCAPE => apresentar(false),
            VK_F11 => apresentar(false),
            VK_LEFT | VK_UP | VK_PRIOR | VK_BACK => passar(-1),
            VK_RIGHT | VK_DOWN | VK_NEXT | VK_RETURN => passar(1),
            VK_SPACE => {
                a().pausada = !a().pausada;
                invalidate();
            }
            VK_HOME => go_page(0),
            VK_END => go_page(a().pages.len() as i32 - 1),
            _ if ctrl && shift && k == 0x46 => apresentar(false),
            _ => {}
        }
        return true;
    }
    if painel::tecla(k) {
        return true;
    }
    if a().ocr && k == VK_ESCAPE.0 {
        a().ocr = false;
        invalidate();
        return true;
    }
    if ctrl && alt {
        let c = match k {
            0x47 => C_IR,
            0x43 => C_COR,
            0x49 => C_TAMANHO,
            0x48 => C_ESPELHAR_H,
            0x56 => C_ESPELHAR_V,
            0x5A => C_VERSOES,
            0x31..=0x36 => C_LATERAL + (k - 0x31) as i32,
            _ => return false,
        };
        comando(c);
        return true;
    }
    // Ctrl+A numa imagem: o texto lido ou a imagem toda
    if ctrl && k == 0x41 && !shift && !busca::aberta() && (!a().pdf || a().markup || lateral::folha()) {
        comando(C_SEL_TUDO);
        return true;
    }
    if !(ctrl && shift) && busca::tecla(k) {
        return true;
    }
    if ctrl {
        let c = match k {
            0x4F if shift => C_OCR,
            0x4F => C_ABRIR,
            0x4E => C_NOVO_AREA,
            0x53 if shift => C_EXPORTAR,
            0x53 => C_SALVAR,
            0x50 => C_IMPRIMIR,
            0x5A if shift => C_REFAZER,
            0x5A => C_DESFAZER,
            0x59 => C_REFAZER,
            0x58 if shift => C_RISCAR,
            0x58 => C_CORTAR,
            0x43 if shift => C_ASSUNTO,
            0x43 => C_COPIAR,
            0x56 => C_COLAR,
            0x41 if shift => C_MARCAR,
            0x41 => C_SEL_TUDO,
            0x57 => {
                unsafe {
                    let _ = PostMessageW(h, WM_CLOSE, WPARAM(0), LPARAM(0));
                }
                return true;
            }
            0x52 => C_ROT_D,
            0x4C => C_ROT_E,
            0x49 if shift => C_INSERIR,
            0x49 => C_INFO,
            0x4B if shift => C_FUNDO,
            0x4B => C_RECORTAR,
            0x48 if shift => C_DESTACAR,
            0x55 if shift => C_SUBLINHAR,
                        0x44 => C_MARCADOR,
            0x46 if shift => C_APRESENTAR,
            0x39 => C_AJUSTAR,
            0x31..=0x33 => C_VISTA + (k - 0x31) as i32,
            _ if k == VK_OEM_PLUS.0 || k == VK_ADD.0 => C_ZOOM_MAIS,
            _ if k == VK_OEM_MINUS.0 || k == VK_SUBTRACT.0 => C_ZOOM_MENOS,
            _ if k == 0x30 || k == VK_NUMPAD0.0 => C_REAL,
            _ if k == VK_OEM_4.0 => C_VOLTAR,
            _ if k == VK_OEM_6.0 => C_AVANCAR,
            _ if k == VK_OEM_COMMA.0 => C_AJUSTES,
            _ => return false,
        };
        comando(c);
        return true;
    }
    let pdf = a().pdf;
    let (_, vh) = view_size();
    let n = a().pages.len() as i32;
    let por_pagina = vista() == 1;
    // digitando na busca, estas são do campo
    if busca::aberta() && matches!(VIRTUAL_KEY(k), VK_OEM_3 | VK_DELETE | VK_BACK | VK_RETURN) {
        return false;
    }
    match VIRTUAL_KEY(k) {
        VK_F11 => comando(C_TELA),
        VK_OEM_3 => comando(C_LUPA),
        VK_DELETE | VK_BACK => comando(C_APAGAR),
        VK_RETURN if a().selecao.is_some() => comando(C_RECORTAR),
        VK_LEFT => {
            if !pdf {
                neighbor(-1)
            } else if por_pagina {
                go_page(current_page() as i32 - 1)
            } else {
                scroll(-60.0, 0.0)
            }
        }
        VK_RIGHT => {
            if !pdf {
                neighbor(1)
            } else if por_pagina {
                go_page(current_page() as i32 + 1)
            } else {
                scroll(60.0, 0.0)
            }
        }
        VK_UP => scroll(0.0, -60.0),
        VK_DOWN => scroll(0.0, 60.0),
        VK_SPACE => scroll(0.0, if shift { -vh * 0.9 } else { vh * 0.9 }),
        VK_PRIOR => {
            if pdf {
                go_page(current_page() as i32 - 1)
            } else {
                scroll(0.0, -vh * 0.9)
            }
        }
        VK_NEXT => {
            if pdf {
                go_page(current_page() as i32 + 1)
            } else {
                scroll(0.0, vh * 0.9)
            }
        }
        VK_HOME => go_page(0),
        VK_END => go_page(n - 1),
        VK_ESCAPE => {
            if a().selecao.is_some() || a().mascara.is_some() || a().sel.is_some() {
                a().selecao = None;
                a().mascara = None;
                a().sel = None;
                invalidate();
            } else if a().lupa {
                comando(C_LUPA)
            } else if lateral::folha() {
                lateral::mudar_modo(lateral::MINIATURAS)
            } else if !a().marcados.is_empty() {
                a().marcados.clear();
                invalidate();
            } else if a().tela_cheia.is_some() {
                tela_cheia(false)
            } else if !a().fit {
                comando(C_AJUSTAR)
            }
        }
        _ => return false,
    }
    true
}

fn soltar_arquivos(hd: HDROP) {
    let mut v = Vec::new();
    let mut p = POINT::default();
    unsafe {
        let n = DragQueryFileW(hd, u32::MAX, None);
        for i in 0..n {
            let len = DragQueryFileW(hd, i, None) as usize;
            let mut b = vec![0u16; len + 1];
            let k = DragQueryFileW(hd, i, Some(&mut b)) as usize;
            v.push(from_w(&b[..k]));
        }
        let _ = DragQueryPoint(hd, &mut p);
        DragFinish(hd);
    }
    // o que saiu daqui mesmo (páginas arrastadas para fora e largadas de volta) não entra de novo
    let nosso = sistema::temporario("").to_string_lossy().to_lowercase();
    v.retain(|f| !f.to_lowercase().starts_with(&nosso));
    if v.is_empty() || v.iter().all(|f| f.eq_ignore_ascii_case(&a().path)) {
        return;
    }
    let s = sc();
    if lateral::soltar_arquivos(&v, p.x as f32 / s, p.y as f32 / s) {
        return;
    }
    doc::abrir_varios(&v);
}

extern "system" fn wnd_proc(h: HWND, m: u32, w_: WPARAM, l: LPARAM) -> LRESULT {
    unsafe {
        if A.get().is_none() {
            return DefWindowProcW(h, m, w_, l);
        }
        let barra_propria = a().unified && a().tela_cheia.is_none();
        if barra_propria && m == WM_NCCALCSIZE && w_.0 != 0 {
            // macOS 27: sem a barra de cima do Windows (as bordas ficam)
            let p = &mut *(l.0 as *mut NCCALCSIZE_PARAMS);
            let top = p.rgrc[0].top;
            let r = DefWindowProcW(h, m, w_, l);
            p.rgrc[0].top = top;
            if IsZoomed(h).as_bool() {
                let dpi = GetDpiForWindow(h);
                p.rgrc[0].top += GetSystemMetricsForDpi(SM_CYFRAME, dpi) + GetSystemMetricsForDpi(SM_CXPADDEDBORDER, dpi);
            }
            return r;
        }
        if barra_propria && m == WM_NCHITTEST {
            // arrasta pela barra, menos pelos botões
            let r = DefWindowProcW(h, m, w_, l);
            if r.0 != HTCLIENT as isize {
                return r;
            }
            let p = screen_to_client(h, l);
            let s = sc();
            let (x, y) = (p.x as f32 / s, p.y as f32 / s);
            if !IsZoomed(h).as_bool() && p.y < (5.0 * s) as i32 {
                return LRESULT(HTTOP as isize);
            }
            if y >= TOOLH || x < comum::semaforo::faixa_esq() || a().btns.iter().any(|b| hit(&b.r, x, y)) || hit(&a().proxy, x, y) {
                return LRESULT(HTCLIENT as isize);
            }
            return LRESULT(HTCAPTION as isize);
        }
        if a().unified && m == WM_SETTEXT {
            return comum::app2d::troca_titulo(h, || DefWindowProcW(h, m, w_, l));
        }
        let ponto = || {
            let s = sc();
            (get_x_lparam(l) as f32 / s, get_y_lparam(l) as f32 / s, get_x_lparam(l), get_y_lparam(l))
        };
        if matches!(m, WM_LBUTTONDOWN | WM_LBUTTONUP | WM_RBUTTONUP | WM_MOUSEMOVE) && (m != WM_MOUSEMOVE || w_.0 & 1 != 0) {
            use std::io::Write;
            let mut o = POINT::default();
            let _ = ClientToScreen(h, &mut o);
            let mut c = POINT::default();
            let _ = GetCursorPos(&mut c);
            let mut wr = RECT::default();
            let _ = GetWindowRect(h, &mut wr);
            if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open("C:\\wacos-teste\\pv.log") {
                let _ = writeln!(f, "msg={m:x} lp={},{} cursor={},{} origin={},{} win={},{} sc={}", get_x_lparam(l), get_y_lparam(l), c.x, c.y, o.x, o.y, wr.left, wr.top, sc());
            }
        }
        match m {
            WM_PAINT => {
                let mut ps = PAINTSTRUCT::default();
                BeginPaint(h, &mut ps);
                if a().foto.is_none() {
                    paint();
                }
                let _ = EndPaint(h, &ps);
            }
            WM_ERASEBKGND => return LRESULT(1),
            WM_SIZE => {
                if let Some(r) = &a().hrt {
                    let _ = r.Resize(&D2D_SIZE_U { width: loword(l.0 as usize), height: hiword(l.0 as usize) });
                }
                clamp_scroll();
                invalidate();
            }
            WM_DPICHANGED => {
                let r = &*(l.0 as *const RECT);
                let _ = SetWindowPos(h, None, r.left, r.top, r.right - r.left, r.bottom - r.top, SWP_NOZORDER | SWP_NOACTIVATE);
                if let Some(rt) = &a().hrt {
                    rt.SetDpi(hiword(w_.0) as f32, hiword(w_.0) as f32);
                }
                invalidate();
            }
            WM_SETTINGCHANGE => {
                refazer_bitmaps();
                invalidate();
            }
            WM_TIMER if w_.0 == 7 => foto_check(),
            WM_TIMER if w_.0 == 11 => {
                if !a().pages.is_empty() {
                    let _ = KillTimer(h, 11);
                    if let Some(t) = a().buscar_foto.take() {
                        busca::abrir_com(&t);
                    }
                }
            }
            WM_TIMER if w_.0 == T_GIF => gif_tick(),
            WM_TIMER if w_.0 == painel::T_ESTIMA => painel::estimar(),
            WM_TIMER if w_.0 == T_SLIDE => {
                if a().apresentando && !a().pausada {
                    passar(1);
                }
            }
            WM_TIMER if w_.0 == T_COPIADO => {
                let _ = KillTimer(h, T_COPIADO);
                a().copiado = false;
                a().copiado_txt = false;
                invalidate();
            }
            WM_PV_ASK => open_dialog(),
            WM_PV_INFO => {
                let info = Box::from_raw(l.0 as *mut render::InfoResult);
                if info.gen == a().gen {
                    a().error = info.error.clone();
                    a().pages = info.sizes.iter().map(|&(pw, ph)| Page { w: pw, h: ph, ..Default::default() }).collect();
                    edicao::chegou(&info.error);
                    // depois de mudar páginas a vista volta para onde estava
                    clamp_scroll();
                    invalidate();
                }
            }
            edicao::WM_PV_CAMPO => edicao::mensagem_campo(w_.0 == 1, l.0),
            edicao::WM_PV_SENHA => edicao::mensagem_senha(),
            leitor::WM_PV_PALAVRAS => busca::chegou(*Box::from_raw(l.0 as *mut leitor::Lido)),
            WM_CHAR => {
                if !a().apresentando && !painel::letra(w_.0 as u16) {
                    busca::letra(w_.0 as u16);
                }
            }
            WM_PV_PAGE => {
                let r = Box::from_raw(l.0 as *mut render::PageResult);
                if r.gen == a().gen && (r.page as usize) < a().pages.len() {
                    if let Some(rt) = a().rt.clone() {
                        let i = r.page as usize;
                        let bmp = if r.px.is_empty() { None } else { bitmap_pdf(&rt, r.w, r.h, &r.px) };
                        let p = &mut a().pages[i];
                        if r.mini {
                            p.mini = bmp;
                        } else {
                            p.pending = false;
                            if let Some(b) = bmp {
                                p.bmp = Some(b);
                                p.rendered_w = r.width;
                                p.pw = r.w;
                                p.ph = r.h;
                                p.px = r.px;
                            }
                            // as páginas longe da vista soltam os pixels (um PDF grande não enche a memória)
                            let c = current_page();
                            for (k, p) in a().pages.iter_mut().enumerate() {
                                if k.abs_diff(c) > 8 && !p.pending {
                                    p.bmp = None;
                                    p.px = Vec::new();
                                    p.rendered_w = 0;
                                }
                            }
                        }
                        invalidate();
                    }
                }
            }
            WM_MOUSEWHEEL | WM_MOUSEHWHEEL => {
                let d = wheel_delta(w_) / 120.0;
                let keys = loword(w_.0) as u32;
                let p = screen_to_client(h, l);
                let (x, y) = (p.x as f32 / sc(), p.y as f32 / sc());
                if a().ocr && m == WM_MOUSEWHEEL {
                    comum::liquido::rolar_campo(&mut a().ocr_scroll, -d * 36.0, ocr_max_scroll(), h); // rolagem com mola e elástico (Animações líquidas)
                    invalidate();
                    return LRESULT(0);
                }
                if painel::roda(x, y, d) || (keys & 0x0008 == 0 && lateral::roda(x, y, d)) {
                    return LRESULT(0);
                }
                if m == WM_MOUSEWHEEL && keys & 0x0008 != 0 {
                    set_zoom(zoom() * 1.15f32.powf(d), Some(p));
                } else if m == WM_MOUSEHWHEEL || keys & 0x0004 != 0 {
                    scroll(if m == WM_MOUSEHWHEEL { d * 60.0 } else { -d * 60.0 }, 0.0);
                } else {
                    scroll(0.0, -d * 80.0);
                }
            }
            WM_LBUTTONDOWN => {
                let (x, y, px, py) = ponto();
                mouse_apertou(h, x, y, px, py);
            }
            WM_MOUSEMOVE => {
                let (x, y, px, py) = ponto();
                mouse_moveu(h, x, y, px, py);
            }
            WM_MOUSELEAVE => {
                if a().hover_btn >= 0 || a().pressed != -1 {
                    a().hover_btn = -1;
                    a().pressed = -1;
                    invalidate();
                }
            }
            WM_LBUTTONUP => {
                let (x, y, px, py) = ponto();
                mouse_soltou(x, y, px, py);
            }
            WM_RBUTTONUP => {
                let (x, y, px, py) = ponto();
                botao_direito(x, y, px, py);
            }
            WM_PV_TEXTO => {
                if !a().text.0.is_null() && GetFocus() != a().text {
                    marca::commit_text();
                }
            }
            WM_LBUTTONDBLCLK => {
                let (x, y, px, py) = ponto();
                let na_barra = a().btns.iter().any(|b| hit(&b.r, x, y)) || a().mbtns.iter().any(|b| hit(&b.r, x, y));
                if na_barra || painel::clique(x, y) {
                    // duas vezes rápido no mesmo botão conta duas
                    if na_barra {
                        mouse_apertou(h, x, y, px, py);
                    }
                    return LRESULT(0);
                }
                if lateral::duplo(x, y) || y <= a().tb {
                    return LRESULT(0);
                }
                if a().markup {
                    marca::duplo(x, y);
                    return LRESULT(0);
                }
                if busca::duplo(x, y) {
                    return LRESULT(0);
                }
                // duplo clique na página: alterna entre ajustar e tamanho real
                if a().fit {
                    set_zoom(1.0, Some(POINT { x: px, y: py }));
                } else {
                    ajustar_a_janela();
                }
            }
            WM_SETCURSOR => {
                if loword(l.0 as usize) == HTCLIENT {
                    let mut p = POINT::default();
                    let _ = GetCursorPos(&mut p);
                    let _ = ScreenToClient(h, &mut p);
                    let (x, y) = (p.x as f32 / sc(), p.y as f32 / sc());
                    let no_documento = y > a().tb && x > side_w() && !a().pages.is_empty() && !lateral::folha();
                    let c = if a().painel.is_some() || a().ocr {
                        IDC_ARROW
                    } else if !a().markup && (edicao::sobre_campo(x, y) || link_em(x, y).is_some()) {
                        IDC_HAND
                    } else if let Some(c) = busca::ponteiro(x, y) {
                        c
                    } else if no_documento {
                        if a().markup {
                            if a().tool == T_TEXT {
                                IDC_IBEAM
                            } else {
                                IDC_CROSS
                            }
                        } else {
                            IDC_HAND
                        }
                    } else {
                        IDC_ARROW
                    };
                    SetCursor(LoadCursorW(None, c).unwrap_or_default());
                    return LRESULT(1);
                }
                return DefWindowProcW(h, m, w_, l);
            }
            WM_KEYDOWN => {
                if !tecla(h, w_.0 as u16) {
                    return DefWindowProcW(h, m, w_, l);
                }
            }
            WM_DROPFILES => soltar_arquivos(HDROP(w_.0 as *mut c_void)),
            WM_CLOSE => {
                if !doc::pode_largar() {
                    return LRESULT(0);
                }
                edicao::novo_documento();
                // só se vazia: o que foi arrastado para fora pode estar em uso
                let _ = std::fs::remove_dir(sistema::temporario(""));
                let _ = DestroyWindow(h);
            }
            WM_QUERYENDSESSION => return LRESULT(doc::pode_largar() as isize),
            WM_DESTROY => {
                render::sair();
                PostQuitMessage(0);
            }
            _ => return DefWindowProcW(h, m, w_, l),
        }
        LRESULT(0)
    }
}

fn fmt(fam: &str, size: f32, wt: DWRITE_FONT_WEIGHT, al: DWRITE_TEXT_ALIGNMENT, pa: DWRITE_PARAGRAPH_ALIGNMENT) -> IDWriteTextFormat {
    let f = cjk::format(dw(), fam, wt, DWRITE_FONT_STYLE_NORMAL, size, "").or_else(|| cjk::format(dw(), "Segoe UI", wt, DWRITE_FONT_STYLE_NORMAL, size, "")).expect("fonte");
    unsafe {
        let _ = comum::cjk::alinhar(&f, al);
        let _ = f.SetParagraphAlignment(pa);
        let _ = comum::cjk::quebrar(&f, DWRITE_WORD_WRAPPING_NO_WRAP);
    }
    f
}

fn main() {
    if !app2d::init() {
        std::process::exit(1);
    }
    let foto = arg_valor("--foto");
    // os arquivos: os argumentos que não são opção nem valor de opção
    let args: Vec<String> = std::env::args().skip(1).collect();
    let arquivos: Vec<String> = args
        .iter()
        .enumerate()
        .filter(|(i, s)| !s.starts_with("--") && (*i == 0 || !matches!(args[i - 1].as_str(), "--foto" | "--lista" | "--buscar")))
        .map(|(_, s)| s.clone())
        .collect();
    // aberto só com um vídeo/música (Abrir com, associação do Windows): entrega ao app certo e nem abre a janela
    if foto.is_none() && arg_valor("--lista").is_none() {
        if let [um] = arquivos.as_slice() {
            if !sistema::is_pdf(um) && !sistema::is_image(um) && !std::path::Path::new(um).is_dir() && comum::nomes::abrir_no_app_mac_sempre(um) {
                std::process::exit(0);
            }
        }
    }
    let fam = ["SF Pro Text", "Inter"].into_iter().find(|f| app2d::has_font(f)).unwrap_or("Segoe UI");
    let (lead, cen) = (DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_TEXT_ALIGNMENT_CENTER);
    let pc_ = DWRITE_PARAGRAPH_ALIGNMENT_CENTER;
    let tf_title = fmt(fam, 13.0, DWRITE_FONT_WEIGHT_SEMI_BOLD, lead, pc_);
    // texto dos painéis: no topo e com quebra de linha
    let tf_corpo = fmt(fam, 12.0, DWRITE_FONT_WEIGHT_NORMAL, lead, DWRITE_PARAGRAPH_ALIGNMENT_NEAR);
    let _ = comum::cjk::quebrar(&tf_corpo, DWRITE_WORD_WRAPPING_WRAP);
    let tf_empty = fmt(fam, 14.0, DWRITE_FONT_WEIGHT_NORMAL, cen, pc_);
    unsafe {
        let _ = comum::cjk::quebrar(&tf_empty, DWRITE_WORD_WRAPPING_WRAP);
        if let Ok(e) = dw().CreateEllipsisTrimmingSign(&tf_title) {
            let t = DWRITE_TRIMMING { granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER, delimiter: 0, delimiterCount: 0 };
            let _ = tf_title.SetTrimming(&t, &e);
        }
    }
    let Ok(wic) = (unsafe { CoCreateInstance::<_, IWICImagingFactory>(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER) }) else { std::process::exit(1) };
    let round = unsafe {
        let sp = D2D1_STROKE_STYLE_PROPERTIES { startCap: D2D1_CAP_STYLE_ROUND, endCap: D2D1_CAP_STYLE_ROUND, dashCap: D2D1_CAP_STYLE_ROUND, lineJoin: D2D1_LINE_JOIN_ROUND, miterLimit: 10.0, ..Default::default() };
        d2d().CreateStrokeStyle(&sp, None).ok()
    };
    unsafe {
        // arrastar arquivos para fora precisa do OLE
        let _ = OleInitialize(None);
    }
    comum::ctxmenu::init();
    let zero = rf(0.0, 0.0, 0.0, 0.0);
    *A.get() = Some(App {
        hwnd: HWND::default(),
        rt: None,
        hrt: None,
        br: None,
        wic,
        foto: foto.clone(),
        foto_bmp: None,
        foto_ticks: 0,
        buscar_foto: None,
        tf_sub: fmt(fam, 11.0, DWRITE_FONT_WEIGHT_NORMAL, lead, pc_),
        tf_thumb: fmt(fam, 11.0, DWRITE_FONT_WEIGHT_NORMAL, cen, pc_),
        tf_icon: fmt(if app2d::has_font("Segoe Fluent Icons") { "Segoe Fluent Icons" } else { "Segoe MDL2 Assets" }, 15.0, DWRITE_FONT_WEIGHT_NORMAL, cen, pc_),
        tf_title,
        tf_empty,
        tf_corpo,
        round,
        unified: false,
        tb: TOOLH,
        pages: Vec::new(),
        path: String::new(),
        error: String::new(),
        pdf: false,
        gen: 0,
        img: Rc::new(imagem::Img::default()),
        anns: Vec::new(),
        hist: Default::default(),
        links: Vec::new(),
        colecao: false,
        list: Vec::new(),
        prefs: Default::default(),
        fit: true,
        zoom: 1.0,
        sx: 0.0,
        sy: 0.0,
        pg: 0,
        drag: false,
        drag_at: POINT::default(),
        drag_sx: 0.0,
        drag_sy: 0.0,
        voltar: Vec::new(),
        avancar: Vec::new(),
        lupa: false,
        mouse: pt(0.0, 0.0),
        apresentando: false,
        pausada: false,
        tela_cheia: None,
        antes_cheia: false,
        hover_btn: -1,
        pressed: -1,
        btns: Vec::new(),
        proxy: zero,
        pegando_titulo: None,
        lat: Default::default(),
        thumb_scroll: 0.0,
        marcados: BTreeSet::new(),
        painel: None,
        previa: None,
        markup: false,
        mbtns: Vec::new(),
        drawing: false,
        tool: T_PEN,
        color: 1,
        traco: 1,
        corpo: 1,
        cur: Ann::default(),
        sel: None,
        movendo: None,
        selecao: None,
        sel_pg: 0,
        selecionando_area: false,
        mascara: None,
        varinha_ativa: false,
        link_apertado: None,
        sign: Vec::new(),
        sign_capture: false,
        sign_from: 0,
        text: HWND::default(),
        text_old: 0,
        text_at: pt(0.0, 0.0),
        text_page: -1,
        text_edit: None,
        texto_cancelado: false,
        text_font: HFONT::default(),
        ocr: false,
        copiado: false,
        copiado_txt: false,
        ocr_ok: false,
        ocr_linhas: Vec::new(),
        ocr_scroll: 0.0,
        ocr_altura: 0.0,
        ocr_area: zero,
        ocr_copiar: zero,
        ocr_fechar: zero,
        texto: Default::default(),
    });
    a().prefs = sistema::prefs_ler();
    unsafe {
        let hi: HINSTANCE = GetModuleHandleW(None).unwrap_or_default().into();
        let wc = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            style: CS_DBLCLKS,
            lpfnWndProc: Some(wnd_proc),
            hInstance: hi,
            hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
            hIcon: LoadIconW(hi, PCWSTR(1 as *const u16)).unwrap_or_default(),
            lpszClassName: w!("PreVisualizacaoJanela"),
            ..Default::default()
        };
        RegisterClassExW(&wc);
        // tamanho: 70% x 80% da área de trabalho, no meio (no --foto, 1000 x 700)
        let mut mi = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
        let mut c = POINT::default();
        let _ = GetCursorPos(&mut c);
        let _ = GetMonitorInfoW(MonitorFromPoint(c, MONITOR_DEFAULTTOPRIMARY), &mut mi);
        let wk = mi.rcWork;
        let (ww, hh) = if foto.is_some() { (1000, 700) } else { (1400.min((wk.right - wk.left) * 7 / 10), (wk.bottom - wk.top) * 8 / 10) };
        let mac = if foto.is_some() { false } else { barramac::ligar() };
        let titulo = wz(&tr("Pré-Visualização"));
        let estilo = if foto.is_some() { WS_POPUP } else { WS_OVERLAPPEDWINDOW };
        let Ok(h) = CreateWindowExW(WS_EX_ACCEPTFILES, w!("PreVisualizacaoJanela"), pc(&titulo), estilo, wk.left + (wk.right - wk.left - ww) / 2, wk.top + (wk.bottom - wk.top - hh) / 2, ww, hh, None, None, hi, None) else {
            std::process::exit(1)
        };
        a().hwnd = h;
        app2d::s().wnd = h;
        comum::ampliacao::maximizar_animado_na_thread(); // sem a WacOSWindow.dll (o gancho dela já anima)
        JANELA.store(h.0 as isize, Ordering::SeqCst);
        let dk = BOOL::from(dark());
        let _ = DwmSetWindowAttribute(h, DWMWINDOWATTRIBUTE(20), &dk as *const _ as *const c_void, 4);
        if (mac || foto.is_some()) && comum::tema::vidro() {
            // macOS 27: barra unificada (a DLL só desenha os três botões)
            a().unified = true;
            if foto.is_none() {
                let _ = SetPropW(h, w!("WacOSBarraUnificada"), HANDLE(52 as *mut c_void));
                let _ = SetWindowPos(h, None, 0, 0, 0, 0, SWP_FRAMECHANGED | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE);
            }
        }
        std::thread::spawn(render::pdf_thread);
        let lista = arg_valor("--lista");
        if let Some(lista) = &lista {
            // aberta pelo Fotos: ← / → andam pela biblioteca na ordem da galeria
            a().list = app2d::read_lines(std::path::Path::new(lista)).into_iter().map(|l| l.trim_start_matches('\u{FEFF}').to_string()).filter(|l| !l.is_empty() && (sistema::is_image(l) || sistema::is_pdf(l))).collect();
            let _ = std::fs::remove_file(lista);
        }
        create_res();
        if foto.is_none() {
            let _ = ShowWindow(h, SW_SHOWNORMAL);
            let _ = UpdateWindow(h);
        }
        match arquivos.as_slice() {
            [] if foto.is_none() => {
                let _ = PostMessageW(h, WM_PV_ASK, WPARAM(0), LPARAM(0));
            }
            [] => {}
            [um] => doc::open(um),
            v => doc::abrir_varios(v),
        }
        if foto.is_some() {
            if let Some(t) = arg_valor("--buscar") {
                // as páginas do PDF chegam pela fila de mensagens: a busca abre quando elas existirem
                a().buscar_foto = Some(t);
                SetTimer(h, 11, 600, None);
            }
            if tem_arg("--marcar") {
                set_markup(true);
                // um exemplo de cada traço, para a foto
                if !a().pages.is_empty() {
                    let (pw, ph) = (a().pages[0].w, a().pages[0].h);
                    let k = marca::escala();
                    let r = |x: f32, y: f32| pt(pw * x, ph * y);
                    let ex = [(T_RECT, 1, vec![r(0.1, 0.1), r(0.45, 0.4)]), (T_OVAL, 5, vec![r(0.55, 0.15), r(0.9, 0.45)]), (T_ARROW, 4, vec![r(0.2, 0.8), r(0.6, 0.55)]), (T_PEN, 2, (0..40).map(|i| r(0.1 + i as f32 * 0.02, 0.7 + (i as f32 * 0.4).sin() * 0.05)).collect())];
                    for (t, c, pts) in ex {
                        a().anns.push(Ann { page: 0, tool: t, col: COLORS[c], pts, w: 3.0 * k, ..Default::default() });
                    }
                    a().anns.push(Ann { page: 0, tool: T_TEXT, col: COLORS[0], pts: vec![r(0.55, 0.75)], text: "Rust".into(), size: 18.0 * k, ..Default::default() });
                }
            }
            SetTimer(h, 7, 300, None);
        }
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
}
