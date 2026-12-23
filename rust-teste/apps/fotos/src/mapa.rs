//! O Mapa do Fotos: as fotos com localização em cima do mapa do OpenStreetMap, agrupadas; arrastar, a rodinha e o
//! clique duplo mexem nele, e um clique num grupo aproxima ou mostra as fotos.
//!
//! Os quadrados do mapa vêm de tile.openstreetmap.org só enquanto esta vista está aberta, dois de cada vez, e ficam
//! guardados em %LOCALAPPDATA%\WacOS\mapa por 30 dias (a política deles pede um programa identificado, cache e o
//! crédito na tela). As coordenadas são lidas das próprias fotos e guardadas em fotos-gps.txt.

use std::collections::{HashMap, HashSet, VecDeque};
use std::path::PathBuf;
use std::sync::{Arc, Condvar, Mutex};

use comum::windows::Storage::StorageFile;
use comum::windows::Win32::Networking::WinHttp::*;

use super::mercator::{agrupar, projetar, Vista, LADO};
use super::*;

pub const WM_GPS: u32 = WM_APP + 7;
pub const WM_TILE: u32 = WM_APP + 8;
const CACHE: &str = "fotos-gps.txt";
const AGENTE: &str = "WacOSPhotos/1.0";
const VALE: std::time::Duration = std::time::Duration::from_secs(30 * 24 * 3600);
const GRUPO: f32 = 58.0;

type Chave = (u32, u32, u32);
type Pixels = (u32, u32, Vec<u8>);

enum Quadrado {
    Chegou(Pixels),
    Pronto(ID2D1Bitmap),
    /// não veio; tenta de novo depois deste instante (ms)
    Falhou(u64),
}

#[derive(Default)]
struct Pedidos {
    fila: VecDeque<Chave>,
    andando: HashSet<Chave>,
}

/// o que se sabe de uma foto: a data do arquivo e onde foi tirada
#[derive(Clone, Copy)]
pub struct Local {
    quando: u64,
    onde: Option<(f64, f64)>,
}

#[derive(Default)]
pub struct Estado {
    gps: HashMap<String, Local>,
    cache_lido: bool,
    lendo: bool,
    /// as fotos com localização: o ponto no mapa e o caminho
    pontos: Vec<(f64, f64)>,
    caminhos: Vec<String>,
    vista: Option<Vista>,
    /// a pessoa já mexeu no mapa (não reenquadrar)
    mexeu: bool,
    area: RectF,
    /// onde o arrasto está e se já andou
    arrasto: Option<(f32, f32, bool)>,
    grupos: Vec<(RectF, Vec<usize>)>,
    botoes: Vec<(i32, RectF)>,
    quadrados: HashMap<Chave, Quadrado>,
    pedidos: Option<Arc<(Mutex<Pedidos>, Condvar)>>,
}

fn e() -> &'static mut Estado {
    &mut a().mapa
}

fn ler_cache() {
    if e().cache_lido {
        return;
    }
    e().cache_lido = true;
    for l in read_lines(&data_path(CACHE)) {
        let mut p = l.splitn(4, '\t');
        let (Some(q), Some(lat), Some(lon), Some(caminho)) = (p.next(), p.next(), p.next(), p.next()) else { continue };
        let Ok(quando) = q.parse() else { continue };
        let onde = lat.parse().ok().zip(lon.parse().ok());
        e().gps.insert(caminho.to_string(), Local { quando, onde });
    }
}
fn gravar_cache() {
    let v: Vec<String> = a()
        .all
        .iter()
        .filter_map(|it| {
            let l = e().gps.get(&it.path)?;
            let (lat, lon) = l.onde.map_or(("-".to_string(), "-".to_string()), |(x, y)| (x.to_string(), y.to_string()));
            Some(format!("{}\t{lat}\t{lon}\t{}", l.quando, it.path))
        })
        .collect();
    write_lines(&data_path(CACHE), &v);
}

/// a latitude e a longitude que o Windows lê do arquivo (EXIF, HEIC ou o vídeo)
fn localizacao(caminho: &str, video: bool) -> Option<(f64, f64)> {
    let f = StorageFile::GetFileFromPathAsync(&HSTRING::from(caminho)).ok()?.get().ok()?;
    let props = f.Properties().ok()?;
    let (lat, lon) = if video {
        let p = props.GetVideoPropertiesAsync().ok()?.get().ok()?;
        (p.Latitude().ok()?.Value().ok()?, p.Longitude().ok()?.Value().ok()?)
    } else {
        let p = props.GetImagePropertiesAsync().ok()?.get().ok()?;
        (p.Latitude().ok()?.Value().ok()?, p.Longitude().ok()?.Value().ok()?)
    };
    let valido = lat.is_finite() && lon.is_finite() && lat.abs() <= 90.0 && lon.abs() <= 180.0 && (lat, lon) != (0.0, 0.0);
    valido.then_some((lat, lon))
}

/// ao abrir a vista e quando a varredura termina: lê numa thread as fotos que ainda não têm a resposta guardada
pub fn atualizar(h: HWND) {
    ler_cache();
    e().mexeu = false;
    e().vista = None;
    juntar();
    if e().lendo {
        return;
    }
    let falta: Vec<(String, u64, bool)> = a().all.iter().filter(|it| e().gps.get(&it.path).is_none_or(|l| l.quando != it.time)).map(|it| (it.path.clone(), it.time, it.video)).collect();
    if falta.is_empty() {
        return;
    }
    e().lendo = true;
    let janela = h.0 as usize;
    std::thread::spawn(move || unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let mut lote = Vec::new();
        let n = falta.len();
        for (i, (caminho, quando, video)) in falta.into_iter().enumerate() {
            let onde = localizacao(&caminho, video);
            lote.push((caminho, Local { quando, onde }));
            if lote.len() >= 100 || i + 1 == n {
                let fim = i + 1 == n;
                let ptr = Box::into_raw(Box::new(std::mem::take(&mut lote)));
                if PostMessageW(HWND(janela as *mut c_void), WM_GPS, WPARAM(fim as usize), LPARAM(ptr as isize)).is_err() {
                    drop(Box::from_raw(ptr));
                    break;
                }
            }
        }
        CoUninitialize();
    });
}

pub fn chegaram_locais(lote: Vec<(String, Local)>, fim: bool) {
    e().gps.extend(lote);
    if fim {
        e().lendo = false;
        gravar_cache();
    }
    juntar();
    invalidate();
}

fn juntar() {
    let (mut pontos, mut caminhos) = (Vec::new(), Vec::new());
    for it in &a().all {
        if let Some((lat, lon)) = e().gps.get(&it.path).and_then(|l| l.onde) {
            pontos.push(projetar(lat, lon));
            caminhos.push(it.path.clone());
        }
    }
    e().pontos = pontos;
    e().caminhos = caminhos;
    if !e().mexeu {
        e().vista = None;
    }
}

// ---- os quadrados do mapa

fn pasta() -> PathBuf {
    let p = PathBuf::from(std::env::var_os("LOCALAPPDATA").unwrap_or_default()).join("WacOS").join("mapa");
    let _ = std::fs::create_dir_all(&p);
    p
}

/// uma conexão com o servidor do mapa, reaproveitada pela thread
struct Rede {
    sessao: *mut c_void,
    conexao: *mut c_void,
}
impl Rede {
    unsafe fn abrir() -> Option<Rede> {
        let sessao = WinHttpOpen(pc(&wz(AGENTE)), WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, PCWSTR::null(), PCWSTR::null(), 0);
        if sessao.is_null() {
            return None;
        }
        let _ = WinHttpSetTimeouts(sessao, 8000, 8000, 12000, 12000);
        let conexao = WinHttpConnect(sessao, pc(&wz("tile.openstreetmap.org")), INTERNET_DEFAULT_HTTPS_PORT, 0);
        if conexao.is_null() {
            let _ = WinHttpCloseHandle(sessao);
            return None;
        }
        Some(Rede { sessao, conexao })
    }
    unsafe fn baixar(&self, (z, x, y): Chave) -> Option<Vec<u8>> {
        let caminho = wz(&format!("/{z}/{x}/{y}.png"));
        let p = WinHttpOpenRequest(self.conexao, pc(&wz("GET")), pc(&caminho), PCWSTR::null(), PCWSTR::null(), std::ptr::null(), WINHTTP_FLAG_SECURE);
        if p.is_null() {
            return None;
        }
        let r = (|| {
            WinHttpSendRequest(p, None, None, 0, 0, 0).ok()?;
            WinHttpReceiveResponse(p, std::ptr::null_mut()).ok()?;
            let (mut status, mut n) = (0u32, 4u32);
            WinHttpQueryHeaders(p, WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER, PCWSTR::null(), Some(&mut status as *mut u32 as *mut c_void), &mut n, std::ptr::null_mut()).ok()?;
            if status != 200 {
                return None;
            }
            let mut corpo = Vec::new();
            let mut b = [0u8; 8192];
            loop {
                let mut lido = 0u32;
                WinHttpReadData(p, b.as_mut_ptr() as *mut c_void, b.len() as u32, &mut lido).ok()?;
                if lido == 0 {
                    return Some(corpo);
                }
                corpo.extend_from_slice(&b[..lido as usize]);
                if corpo.len() > 1 << 20 {
                    return None;
                }
            }
        })();
        let _ = WinHttpCloseHandle(p);
        r
    }
}
impl Drop for Rede {
    fn drop(&mut self) {
        unsafe {
            let _ = WinHttpCloseHandle(self.conexao);
            let _ = WinHttpCloseHandle(self.sessao);
        }
    }
}

unsafe fn decodificar(png: &[u8]) -> Option<Pixels> {
    let f: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).ok()?;
    let s = f.CreateStream().ok()?;
    s.InitializeFromMemory(png).ok()?;
    let d = f.CreateDecoderFromStream(&s, std::ptr::null(), WICDecodeMetadataCacheOnDemand).ok()?;
    let c = f.CreateFormatConverter().ok()?;
    c.Initialize(&d.GetFrame(0).ok()?, &GUID_WICPixelFormat32bppPBGRA, WICBitmapDitherTypeNone, None, 0.0, WICBitmapPaletteTypeCustom).ok()?;
    let (mut w_, mut h) = (0, 0);
    c.GetSize(&mut w_, &mut h).ok()?;
    if w_ == 0 || h == 0 || w_ > 1024 || h > 1024 {
        return None;
    }
    let mut px = vec![0u8; (w_ * h * 4) as usize];
    c.CopyPixels(std::ptr::null(), w_ * 4, &mut px).ok()?;
    Some((w_, h, px))
}

fn operario(q: Arc<(Mutex<Pedidos>, Condvar)>, janela: usize) {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let mut rede = None;
        loop {
            let k = {
                let (m, cv) = &*q;
                let mut g = m.lock().unwrap();
                loop {
                    if let Some(k) = g.fila.pop_front() {
                        g.andando.insert(k);
                        break k;
                    }
                    g = cv.wait(g).unwrap();
                }
            };
            let arquivo = pasta().join(format!("{}-{}-{}.png", k.0, k.1, k.2));
            let novo = arquivo.metadata().and_then(|m| m.modified()).is_ok_and(|t| t.elapsed().is_ok_and(|d| d < VALE));
            let mut bytes = if novo { std::fs::read(&arquivo).ok() } else { None };
            if bytes.is_none() {
                if rede.is_none() {
                    rede = Rede::abrir();
                }
                bytes = match rede.as_ref().and_then(|r| r.baixar(k)) {
                    Some(b) => {
                        let _ = std::fs::write(&arquivo, &b);
                        Some(b)
                    }
                    // sem rede, o velho ainda serve
                    None => std::fs::read(&arquivo).ok(),
                };
            }
            let px = bytes.and_then(|b| decodificar(&b));
            let ptr = Box::into_raw(Box::new((k, px)));
            if PostMessageW(HWND(janela as *mut c_void), WM_TILE, WPARAM(0), LPARAM(ptr as isize)).is_err() {
                drop(Box::from_raw(ptr));
            }
            q.0.lock().unwrap().andando.remove(&k);
        }
    }
}

pub fn chegou_quadrado((k, px): (Chave, Option<Pixels>)) {
    let q = match px {
        Some(p) => Quadrado::Chegou(p),
        None => Quadrado::Falhou(unsafe { GetTickCount64() } + 30_000),
    };
    e().quadrados.insert(k, q);
    invalidate();
}

/// pede o que falta do que está na tela (o que saiu dela deixa de ser pedido)
fn pedir(h: HWND, falta: Vec<Chave>) {
    if e().pedidos.is_none() {
        if falta.is_empty() {
            return;
        }
        let q = Arc::new((Mutex::new(Pedidos::default()), Condvar::new()));
        e().pedidos = Some(q.clone());
        for _ in 0..2 {
            let (q, janela) = (q.clone(), h.0 as usize);
            std::thread::spawn(move || operario(q, janela));
        }
    }
    let Some(q) = &e().pedidos else { return };
    let mut g = q.0.lock().unwrap();
    g.fila = falta.into_iter().filter(|k| !g.andando.contains(k)).collect();
    q.1.notify_all();
}

// ---- desenho

pub fn pintar(h: HWND, area: RectF, dark: bool, cinza: Cor, acento: Cor) {
    e().area = area;
    e().grupos.clear();
    e().botoes.clear();
    let (w_, hh) = (area.right - area.left, area.bottom - area.top);
    if w_ < 32.0 || hh < 32.0 {
        return;
    }
    if e().pontos.is_empty() {
        let t = if e().lendo || a().scanning { tr("Lendo os locais das fotos…") } else { tr("Nenhuma foto com localização") };
        app2d::text(&t, tf("smallc"), area, cinza);
        return;
    }
    let v = *e().vista.get_or_insert_with(|| Vista::enquadrar(&e().pontos, w_ as f64, hh as f64, 70.0, 13));
    push_clip(area);
    fill(area, if dark { rgb(56, 58, 62, 1.0) } else { rgb(221, 225, 228, 1.0) }, 0.0);
    let agora = unsafe { GetTickCount64() };
    let mut falta = Vec::new();
    for (col, lin, x, y) in v.quadrados(w_ as f64, hh as f64) {
        let k = (v.z, col, lin);
        if matches!(e().quadrados.get(&k), Some(Quadrado::Chegou(_))) {
            if let Some(Quadrado::Chegou((tw, th, px))) = e().quadrados.remove(&k) {
                if let Some(b) = unsafe { bitmap_bgra(app2d::rt(), tw, th, &px) } {
                    e().quadrados.insert(k, Quadrado::Pronto(b));
                }
            }
        }
        let r = rf(area.left + x as f32, area.top + y as f32, area.left + x as f32 + LADO as f32, area.top + y as f32 + LADO as f32);
        match e().quadrados.get(&k) {
            Some(Quadrado::Pronto(b)) => unsafe { app2d::rt().DrawBitmap(b, Some(&r), 1.0, D2D1_BITMAP_INTERPOLATION_MODE_LINEAR, None) },
            Some(Quadrado::Falhou(ate)) if agora < *ate => {}
            _ => falta.push(k),
        }
    }
    pedir(h, falta);
    // não deixa o mapa acumular sem fim
    if e().quadrados.len() > 400 {
        e().quadrados.retain(|k, _| k.0 == v.z);
    }
    // os grupos de fotos: a foto mais nova de cada um, com a contagem
    for g in agrupar(&e().pontos, v.z, GRUPO as f64 + 6.0) {
        let (x, y) = v.na_tela((g.x, g.y), w_ as f64, hh as f64);
        let (cx, cy) = (area.left + x as f32, area.top + y as f32);
        let r = rf(cx - GRUPO / 2.0, cy - GRUPO / 2.0, cx + GRUPO / 2.0, cy + GRUPO / 2.0);
        if r.right < area.left || r.left > area.right || r.bottom < area.top || r.top > area.bottom {
            continue;
        }
        fill(rf(r.left - 3.0, r.top - 3.0, r.right + 3.0, r.bottom + 3.0), rgb(255, 255, 255, 1.0), 12.0);
        let Some(caminho) = g.itens.last().and_then(|&i| e().caminhos.get(i).cloned()) else { continue };
        miniatura_cheia(&caminho, r, 9.0, agora);
        if g.itens.len() > 1 {
            let n = g.itens.len().to_string();
            let lw = 14.0 + 7.0 * n.len() as f32;
            let b = rf(r.right - lw + 8.0, r.top - 10.0, r.right + 8.0, r.top + 10.0);
            fill(b, acento, 10.0);
            app2d::text(&n, tf("badge"), b, rgb(255, 255, 255, 1.0));
        }
        e().grupos.push((r, g.itens));
    }
    // aproximar e afastar
    let fundo = if dark { rgb(44, 44, 46, 0.95) } else { rgb(255, 255, 255, 0.95) };
    let tinta = if dark { rgb(245, 245, 247, 1.0) } else { rgb(29, 29, 31, 1.0) };
    let z = rf(area.right - 46.0, area.top + 12.0, area.right - 12.0, area.top + 80.0);
    fill(z, fundo, 9.0);
    let (mais, menos) = (rf(z.left, z.top, z.right, z.top + 34.0), rf(z.left, z.top + 34.0, z.right, z.bottom));
    let (mx, my) = ((mais.left + mais.right) / 2.0, (mais.top + mais.bottom) / 2.0);
    line(pt(mx - 7.0, my), pt(mx + 7.0, my), tinta, 1.8);
    line(pt(mx, my - 7.0), pt(mx, my + 7.0), tinta, 1.8);
    let my = (menos.top + menos.bottom) / 2.0;
    line(pt(mx - 7.0, my), pt(mx + 7.0, my), tinta, 1.8);
    e().botoes.push((1, mais));
    e().botoes.push((-1, menos));
    // o crédito que o OpenStreetMap pede
    let c = rf(area.right - 232.0, area.bottom - 22.0, area.right - 6.0, area.bottom - 5.0);
    fill(c, rgb(255, 255, 255, 0.82), 4.0);
    app2d::text("© OpenStreetMap contributors", tf("smallc"), c, rgb(40, 40, 40, 1.0));
    e().botoes.push((0, c));
    pop_clip();
}

// ---- mouse

pub fn zoom(passo: i32, ponto: Option<(f32, f32)>) {
    let ar = e().area;
    let (w_, h) = (ar.right - ar.left, ar.bottom - ar.top);
    let (x, y) = ponto.map_or((w_ / 2.0, h / 2.0), |(x, y)| (x - ar.left, y - ar.top));
    if let Some(v) = &mut e().vista {
        v.zoom(passo, x as f64, y as f64, w_ as f64, h as f64);
        e().mexeu = true;
        invalidate();
    }
}

pub fn apertou(h: HWND, x: f32, y: f32) {
    if !in_rect(&e().area, x, y) {
        return;
    }
    e().arrasto = Some((x, y, false));
    unsafe {
        SetCapture(h);
    }
}

pub fn moveu(x: f32, y: f32) {
    let Some((px, py, andou)) = e().arrasto else { return };
    if !andou && (x - px).abs() < 4.0 && (y - py).abs() < 4.0 {
        return;
    }
    if let Some(v) = &mut e().vista {
        v.arrastar((x - px) as f64, (y - py) as f64);
        e().mexeu = true;
    }
    e().arrasto = Some((x, y, true));
    invalidate();
}

pub fn soltou(x: f32, y: f32) {
    let Some((_, _, andou)) = e().arrasto.take() else { return };
    unsafe {
        let _ = ReleaseCapture();
    }
    if andou {
        return;
    }
    if let Some(&(id, _)) = e().botoes.iter().find(|b| in_rect(&b.1, x, y)) {
        if id == 0 {
            shell_open("https://www.openstreetmap.org/copyright", None);
        } else {
            zoom(id, None);
        }
        return;
    }
    let Some(itens) = e().grupos.iter().rev().find(|g| in_rect(&g.0, x, y)).map(|g| g.1.clone()) else { return };
    let ar = e().area;
    let pontos: Vec<(f64, f64)> = itens.iter().filter_map(|&i| e().pontos.get(i).copied()).collect();
    let perto = Vista::enquadrar(&pontos, (ar.right - ar.left) as f64, (ar.bottom - ar.top) as f64, 90.0, 16);
    let agora = e().vista.map_or(2, |v| v.z);
    // um grupo que ainda se abre aproxima; o resto mostra as fotos
    if pontos.len() > 1 && perto.z > agora && agrupar(&pontos, perto.z, GRUPO as f64 + 6.0).len() > 1 {
        e().vista = Some(perto);
        e().mexeu = true;
        invalidate();
    } else {
        let fotos = itens.iter().filter_map(|&i| e().caminhos.get(i).cloned()).collect();
        abrir_recorte(tr("Fotos deste lugar"), fotos);
    }
}

pub fn duplo(x: f32, y: f32) {
    if in_rect(&e().area, x, y) && !e().grupos.iter().any(|g| in_rect(&g.0, x, y)) && !e().botoes.iter().any(|b| in_rect(&b.1, x, y)) {
        zoom(1, Some((x, y)));
    }
}
