//! Podcasts (o Podcasts do macOS): os mais ouvidos, a busca no diretório da Apple, os programas seguidos, os
//! episódios recentes e a barra de reprodução, tocando pelo MediaPlayer do Windows (WinRT). Os episódios vêm do
//! feed RSS de cada programa; colar o endereço de um feed na busca também abre o programa.
//! O que se segue e onde cada episódio parou fica em %APPDATA%\Shell\podcasts.txt.
//!
//!   WacOSPodcasts [--busca texto] [--feed endereço] [--foto saida.png]
#![windows_subsystem = "windows"]

mod dados;
mod guardados;
#[cfg(test)]
mod testes;

use std::collections::{HashMap, HashSet};
use std::sync::mpsc::{channel, Sender};
use std::sync::{Arc, Mutex};

use comum::app2d::{self, *};
use comum::capas::Capas;
use comum::windows::core::{Result, HSTRING};
use comum::windows::Foundation::{TimeSpan, TypedEventHandler, Uri};
use comum::windows::Media::Core::MediaSource;
use comum::windows::Media::MediaPlaybackType;
use comum::windows::Media::Playback::*;
use comum::windows::Storage::Streams::RandomAccessStreamReference;
use comum::windows::Win32::Foundation::*;
use comum::windows::Win32::Globalization::GetUserDefaultGeoName;
use comum::windows::Win32::Graphics::Direct2D::Common::*;
use comum::windows::Win32::Graphics::Direct2D::*;
use comum::windows::Win32::Graphics::DirectWrite::*;
use comum::windows::Win32::UI::Input::KeyboardAndMouse::*;
use comum::windows::Win32::UI::WindowsAndMessaging::*;
use comum::*;
use dados::{relogio, tempo_curto, Episodio, Programa};
use guardados::{Guardados, Ultimo};

const BARRA: f32 = 52.0;
const LADO: f32 = 220.0;
const TOCADOR: f32 = 78.0;
const LINHA_EP: f32 = 104.0;
const AGENTE: &str = "WacOS-Podcasts/1.0";
const MAX_EPISODIOS: usize = 600;

const WM_LISTA: u32 = WM_APP + 5;
const WM_FEED: u32 = WM_APP + 6;
const WM_CAPA: u32 = WM_APP + 7;
const WM_MIDIA: u32 = WM_APP + 8;
const WM_FIELDLOST: u32 = WM_APP + 77;
const TIMER_POSICAO: usize = 1;
const M_ABERTO: usize = 1;
const M_FIM: usize = 2;
const M_FALHOU: usize = 3;
const M_ESTADO: usize = 4;

const VELOCIDADES: [f64; 6] = [1.0, 1.25, 1.5, 1.75, 2.0, 0.75];

#[derive(Clone, PartialEq)]
enum Vista {
    Inicio,
    Busca(String),
    Programas,
    Recentes,
    Programa(Programa),
}

#[derive(Clone, Copy, PartialEq)]
enum Alvo {
    Campo,
    Aba(u8),
    Seguido(usize),
    Cartao(usize),
    Voltar,
    Seguir,
    Episodio(usize),
    TocarPausar,
    Recuar,
    Avancar,
    Velocidade,
    Linha,
    TentarDeNovo,
}

/// um episódio na tela, com o programa dele
#[derive(Clone)]
struct Item {
    ep: Episodio,
    programa: String,
    capa: String,
}

struct Feed {
    programa: Programa,
    descricao: String,
    episodios: Vec<Episodio>,
}

/// o que uma thread de lista devolve: (início?, o texto buscado, os programas; None = sem resposta)
type Lista = (bool, String, Option<Vec<Programa>>);
type FeedLido = (String, Option<(Programa, String, Vec<Episodio>)>);

struct App {
    vista: Vista,
    anteriores: Vec<(Vista, f32)>,
    paradas: Vec<Programa>,
    paradas_falhou: bool,
    paradas_pedidas: bool,
    achados: HashMap<String, Option<Vec<Programa>>>,
    feeds: HashMap<String, Feed>,
    pedidos: HashSet<String>,
    feeds_falhos: HashSet<String>,
    guardados: Guardados,
    capas: Capas,
    fila_capas: Option<Sender<String>>,
    player: Option<MediaPlayer>,
    /// o player já carregou o `guardados.ultimo`
    carregado: bool,
    erro_audio: bool,
    velocidade: usize,
    ultima_gravada: u32,
    scroll: f32,
    altura: f32,
    hits: Vec<(Alvo, RectF)>,
    itens: Vec<Item>,
    cartoes: Vec<Programa>,
    linha: RectF,
    arrastando: Option<f32>,
}
static A: Global<Option<App>> = Global::new(None);
fn a() -> &'static mut App {
    A.get().as_mut().unwrap()
}

fn enviar<T>(h: usize, m: u32, v: T) {
    let p = Box::into_raw(Box::new(v));
    unsafe {
        if PostMessageW(HWND(h as *mut _), m, WPARAM(0), LPARAM(p as isize)).is_err() {
            drop(Box::from_raw(p));
        }
    }
}

/// o país do Windows ("br"), para os mais ouvidos e a busca
fn pais() -> String {
    let mut b = [0u16; 8];
    let n = unsafe { GetUserDefaultGeoName(&mut b) };
    let s = from_w(&b).to_ascii_lowercase();
    if n > 0 && s.len() == 2 && s.chars().all(|c| c.is_ascii_alphabetic()) {
        s
    } else {
        "us".into()
    }
}

fn baixar_texto(url: &str, max: usize) -> Option<String> {
    rede::get_url(url, AGENTE, max).map(|b| String::from_utf8_lossy(&b).into_owned())
}

fn pedir_paradas() {
    a().paradas_pedidas = true;
    a().paradas_falhou = false;
    let h = wnd().0 as usize;
    std::thread::spawn(move || {
        let cc = pais();
        let topo = |cc: &str| baixar_texto(&format!("https://rss.marketingtools.apple.com/api/v2/{cc}/podcasts/top/50/podcasts.json"), 2 << 20).map(|j| dados::paradas(&j)).filter(|v| !v.is_empty());
        let v = topo(&cc).or_else(|| topo("us"));
        enviar::<Lista>(h, WM_LISTA, (true, String::new(), v));
    });
}

fn buscar(termo: String) {
    let h = wnd().0 as usize;
    a().achados.remove(&termo);
    std::thread::spawn(move || {
        let url = format!("https://itunes.apple.com/search?media=podcast&limit=50&country={}&term={}", pais(), rede::url_encode(&termo));
        let v = baixar_texto(&url, 4 << 20).map(|j| dados::busca(&j));
        enviar::<Lista>(h, WM_LISTA, (false, termo, v));
    });
}

fn pedir_feed(url: &str) {
    if url.is_empty() || !a().pedidos.insert(url.to_string()) {
        return;
    }
    a().feeds_falhos.remove(url);
    let h = wnd().0 as usize;
    let url = url.to_string();
    std::thread::spawn(move || {
        let f = baixar_texto(&url, 32 << 20).and_then(|x| dados::feed(&x, MAX_EPISODIOS));
        enviar::<FeedLido>(h, WM_FEED, (url, f));
    });
}

/// um programa das paradas não traz o feed: o lookup do diretório dá o endereço, e daí vem o feed
fn pedir_por_id(id: u64) {
    let chave = format!("id:{id}");
    if !a().pedidos.insert(chave.clone()) {
        return;
    }
    a().feeds_falhos.remove(&chave);
    let h = wnd().0 as usize;
    std::thread::spawn(move || {
        let achado = baixar_texto(&format!("https://itunes.apple.com/lookup?id={id}"), 1 << 20).and_then(|j| dados::busca(&j).into_iter().next());
        let f = achado.and_then(|p| {
            let (mut meta, d, e) = baixar_texto(&p.feed, 32 << 20).and_then(|x| dados::feed(&x, MAX_EPISODIOS))?;
            meta.feed = p.feed;
            Some((meta, d, e))
        });
        enviar::<FeedLido>(h, WM_FEED, (chave, f));
    });
}

fn capa(chave: &str) -> Option<ID2D1Bitmap> {
    if a().capas.pedir(chave) {
        if let Some(f) = &a().fila_capas {
            let _ = f.send(chave.to_string());
        }
    }
    a().capas.bitmap(chave, rt())
}

/// quatro threads buscam as capas na ordem em que aparecem
fn iniciar_capas() -> Sender<String> {
    let (envia, recebe) = channel::<String>();
    let recebe = Arc::new(Mutex::new(recebe));
    let h = wnd().0 as usize;
    for _ in 0..4 {
        let recebe = recebe.clone();
        std::thread::spawn(move || loop {
            let url = recebe.lock().map(|r| r.recv());
            let Ok(Ok(url)) = url else { break };
            let bytes = rede::get_url(&url, AGENTE, 8 << 20).unwrap_or_default();
            enviar::<(String, Vec<u8>)>(h, WM_CAPA, (url, bytes));
        });
    }
    envia
}

fn salvar() {
    if modo_foto() {
        return;
    }
    write_lines(&data_path("podcasts.txt"), &a().guardados.escrever(esc));
}

// ---------------------------------------------------------------- reprodução
fn sessao() -> Option<MediaPlaybackSession> {
    a().player.as_ref()?.PlaybackSession().ok()
}
fn tocando() -> bool {
    a().carregado && sessao().and_then(|s| s.PlaybackState().ok()).is_some_and(|s| s == MediaPlaybackState::Playing || s == MediaPlaybackState::Buffering || s == MediaPlaybackState::Opening)
}
fn posicao() -> f64 {
    if a().carregado {
        sessao().and_then(|s| s.Position().ok()).map(|t| t.Duration as f64 / 1e7).unwrap_or(0.0)
    } else {
        a().guardados.ultimo.as_ref().and_then(|u| a().guardados.posicao(&u.url)).map(|p| p.segundos as f64).unwrap_or(0.0)
    }
}
fn duracao_atual() -> f64 {
    let d = sessao().filter(|_| a().carregado).and_then(|s| s.NaturalDuration().ok()).map(|t| t.Duration as f64 / 1e7).unwrap_or(0.0);
    if d > 0.0 {
        return d;
    }
    let Some(u) = &a().guardados.ultimo else { return 0.0 };
    a().feeds.values().flat_map(|f| &f.episodios).find(|e| e.url == u.url).map(|e| e.duracao as f64).unwrap_or(0.0)
}
fn ir_para(seg: f64) {
    if let Some(s) = sessao().filter(|_| a().carregado) {
        let t = media_seek_position(seg, duracao_atual());
        let _ = s.SetPosition(TimeSpan { Duration: (t * 1e7) as i64 });
    }
}

/// guarda onde o episódio atual está
fn anotar() {
    if !a().carregado || a().erro_audio {
        return;
    }
    let Some(url) = a().guardados.ultimo.as_ref().map(|u| u.url.clone()) else { return };
    let (p, d) = (posicao(), duracao_atual());
    if p < 1.0 {
        return;
    }
    let ouvido = a().guardados.posicao(&url).is_some_and(|x| x.ouvido) || (d > 60.0 && p > d - 30.0);
    a().guardados.marcar(&url, p as u32, ouvido);
    a().ultima_gravada = p as u32;
    salvar();
}

fn fonte(u: &Ultimo) -> Result<MediaPlaybackItem> {
    let uri = Uri::CreateUri(&HSTRING::from(u.url.as_str()))?;
    let item = MediaPlaybackItem::Create(&MediaSource::CreateFromUri(&uri)?)?;
    let dp = item.GetDisplayProperties()?;
    dp.SetType(MediaPlaybackType::Music)?;
    let m = dp.MusicProperties()?;
    m.SetTitle(&HSTRING::from(u.titulo.as_str()))?;
    m.SetArtist(&HSTRING::from(u.programa.as_str()))?;
    if !u.capa.is_empty() {
        if let Ok(c) = Uri::CreateUri(&HSTRING::from(u.capa.as_str())) {
            dp.SetThumbnail(&RandomAccessStreamReference::CreateFromUri(&c)?)?;
        }
    }
    item.ApplyDisplayProperties(&dp)?;
    Ok(item)
}

/// carrega o `guardados.ultimo` no player e toca (a posição guardada entra quando o áudio abrir)
fn carregar_e_tocar() {
    let Some(u) = a().guardados.ultimo.clone() else { return };
    a().erro_audio = false;
    a().carregado = false;
    if let Some(p) = &a().player {
        if let Ok(item) = fonte(&u) {
            if p.SetSource(&item).is_ok() && p.Play().is_ok() {
                a().carregado = true;
            }
        }
    }
    a().erro_audio = !a().carregado;
}

fn tocar(i: usize) {
    let Some(it) = a().itens.get(i).cloned() else { return };
    if a().guardados.ultimo.as_ref().is_some_and(|u| u.url == it.ep.url) && a().carregado && !a().erro_audio {
        alternar_tocar();
        return;
    }
    anotar();
    a().guardados.ultimo = Some(Ultimo { url: it.ep.url.clone(), titulo: it.ep.titulo.clone(), programa: it.programa, capa: it.capa });
    carregar_e_tocar();
    salvar();
}

fn alternar_tocar() {
    if a().guardados.ultimo.is_none() {
        return;
    }
    if !a().carregado || a().erro_audio {
        carregar_e_tocar();
        return;
    }
    let pausar = tocando();
    if let Some(p) = &a().player {
        let _ = if pausar { p.Pause() } else { p.Play() };
    }
    if pausar {
        anotar();
    }
}

fn criar_player(h: HWND) -> Result<MediaPlayer> {
    let hw = h.0 as usize;
    let avisar = move |k: usize| unsafe {
        let _ = PostMessageW(HWND(hw as *mut _), WM_MIDIA, WPARAM(k), LPARAM(0));
    };
    let p = MediaPlayer::new()?;
    p.SetAutoPlay(false)?;
    p.MediaOpened(&TypedEventHandler::new(move |_, _| {
        avisar(M_ABERTO);
        Ok(())
    }))?;
    p.MediaEnded(&TypedEventHandler::new(move |_, _| {
        avisar(M_FIM);
        Ok(())
    }))?;
    p.MediaFailed(&TypedEventHandler::new(move |_, e: &Option<MediaPlayerFailedEventArgs>| {
        if let Some(e) = e {
            let _ = std::fs::write("C:\\wacos-teste\\midia.txt", format!("{:?} {:?} {}", e.Error(), e.ExtendedErrorCode(), e.ErrorMessage().map(|m| m.to_string()).unwrap_or_default()));
        }
        avisar(M_FALHOU);
        Ok(())
    }))?;
    p.PlaybackSession()?.PlaybackStateChanged(&TypedEventHandler::new(move |_, _| {
        avisar(M_ESTADO);
        Ok(())
    }))?;
    Ok(p)
}

// ---------------------------------------------------------------- navegação
fn ir(v: Vista) {
    if a().vista == v {
        a().scroll = 0.0;
        return;
    }
    let antiga = std::mem::replace(&mut a().vista, v);
    a().anteriores.push((antiga, a().scroll));
    if a().anteriores.len() > 50 {
        a().anteriores.remove(0);
    }
    a().scroll = 0.0;
    preparar();
}
fn voltar() {
    if let Some((v, s)) = a().anteriores.pop() {
        a().vista = v;
        a().scroll = s;
        preparar();
    }
}
/// pede o que a vista atual precisa
fn preparar() {
    match a().vista.clone() {
        Vista::Inicio => {
            if a().paradas.is_empty() && !a().paradas_pedidas {
                pedir_paradas();
            }
        }
        Vista::Busca(t) => {
            if !a().achados.contains_key(&t) {
                buscar(t);
            }
        }
        Vista::Recentes => {
            for p in a().guardados.seguidos.clone() {
                if !a().feeds.contains_key(&p.feed) {
                    pedir_feed(&p.feed);
                }
            }
        }
        Vista::Programa(p) => {
            if p.feed.is_empty() {
                pedir_por_id(p.id);
            } else if !a().feeds.contains_key(&p.feed) {
                pedir_feed(&p.feed);
            }
        }
        Vista::Programas => {}
    }
}
fn abrir_programa(p: Programa) {
    ir(Vista::Programa(p));
}

/// a chave do programa aberto em `feeds` / `pedidos` / `feeds_falhos`
fn chave_de(p: &Programa) -> String {
    if p.feed.is_empty() {
        format!("id:{}", p.id)
    } else {
        p.feed.clone()
    }
}

fn abrir_campo() {
    let r = campo_rect();
    let q = match &a().vista {
        Vista::Busca(t) => t.clone(),
        _ => String::new(),
    };
    field_open(rf(r.left + 28.0, r.top, r.right - 8.0, r.bottom), &q, 13.0, false, |t, key| {
        let t = t.trim().to_string();
        if key != 13 || t.is_empty() {
            return;
        }
        if t.starts_with("https://") || t.starts_with("http://") {
            abrir_programa(Programa { feed: t.clone(), titulo: t, ..Default::default() });
        } else {
            a().achados.remove(&t);
            ir(Vista::Busca(t));
            preparar();
        }
    });
}
fn campo_rect() -> RectF {
    rf(10.0, BARRA, LADO - 10.0, BARRA + 30.0)
}

// ---------------------------------------------------------------- desenho
struct Cores {
    escuro: bool,
    tinta: Cor,
    cinza: Cor,
    fio: Cor,
    roxo: Cor,
}

fn cores() -> Cores {
    let escuro = dark();
    Cores {
        escuro,
        tinta: if escuro { rgb(245, 245, 247, 1.0) } else { rgb(29, 29, 31, 1.0) },
        cinza: if escuro { rgb(152, 152, 157, 1.0) } else { rgb(110, 110, 118, 1.0) },
        fio: if escuro { rgb(255, 255, 255, 0.10) } else { rgb(0, 0, 0, 0.10) },
        // o roxo do Podcasts
        roxo: if escuro { rgb(175, 102, 228, 1.0) } else { rgb(146, 52, 213, 1.0) },
    }
}

/// a capa com cantos redondos; sem imagem, um quadrado com as ondas do app
fn arte(chave: &str, r: RectF, raio: f32) {
    unsafe {
        if let Some(b) = capa(chave) {
            let t = b.GetSize();
            if let (Ok(pincel), true) = (rt().CreateBitmapBrush(&b, None, None), t.width > 0.0 && t.height > 0.0) {
                let (sx, sy) = ((r.right - r.left) / t.width, (r.bottom - r.top) / t.height);
                let m = comum::windows::Foundation::Numerics::Matrix3x2 { M11: sx, M12: 0.0, M21: 0.0, M22: sy, M31: r.left, M32: r.top };
                pincel.SetTransform(&m);
                rt().FillRoundedRectangle(&rr(r, raio, raio), &pincel);
                return;
            }
        }
    }
    let k = (r.right - r.left) / 100.0;
    fill(r, rgb(146, 52, 213, 1.0), raio);
    let c = pt((r.left + r.right) / 2.0, (r.top + r.bottom) / 2.0 - 6.0 * k);
    let branco = rgb(255, 255, 255, 0.92);
    circle(c, 9.0 * k, branco, true, 0.0);
    for raio in [18.0, 29.0] {
        let arco: Vec<Ponto> = (0..=24).map(|i| (130.0 + i as f32 * 11.67).to_radians()).map(|ang| pt(c.x + raio * k * ang.cos(), c.y + raio * k * ang.sin())).collect();
        polyline(&arco, branco, 4.0 * k, false);
    }
    fill(rf(c.x - 6.0 * k, c.y + 13.0 * k, c.x + 6.0 * k, c.y + 34.0 * k), branco, 5.0 * k);
}

fn triangulo(c: Ponto, t: f32, cor: Cor) {
    unsafe {
        let Ok(g) = d2d().CreatePathGeometry() else { return };
        let Ok(s) = g.Open() else { return };
        s.BeginFigure(pt(c.x - t * 0.6, c.y - t), D2D1_FIGURE_BEGIN_FILLED);
        s.AddLine(pt(c.x + t, c.y));
        s.AddLine(pt(c.x - t * 0.6, c.y + t));
        s.EndFigure(D2D1_FIGURE_END_CLOSED);
        let _ = s.Close();
        br().SetColor(&cor);
        rt().FillGeometry(&g, br(), None);
    }
}
fn pausa(c: Ponto, t: f32, cor: Cor) {
    fill(rf(c.x - t * 0.75, c.y - t, c.x - t * 0.2, c.y + t), cor, 1.0);
    fill(rf(c.x + t * 0.2, c.y - t, c.x + t * 0.75, c.y + t), cor, 1.0);
}
/// a seta em círculo com os segundos dentro (voltar 15, avançar 30)
fn salto(c: Ponto, segundos: &str, frente: bool, cor: Cor) {
    let s = if frente { 1.0 } else { -1.0 };
    let pts: Vec<Ponto> = (0..=20).map(|i| (-60.0 + i as f32 * 15.0).to_radians()).map(|ang| pt(c.x + s * 11.0 * ang.cos(), c.y + 11.0 * ang.sin())).collect();
    polyline(&pts, cor, 1.6, false);
    let p = pts[0];
    polyline(&[pt(p.x - s * 5.0, p.y - 2.0), p, pt(p.x - s * 0.5, p.y + 4.5)], cor, 1.6, false);
    text(segundos, &fmt_wa(8.5, DWRITE_FONT_WEIGHT_BOLD, DWRITE_TEXT_ALIGNMENT_CENTER), rf(c.x - 10.0, c.y - 7.0, c.x + 10.0, c.y + 8.0), cor);
}

/// texto em várias linhas, com reticências quando não cabe
fn paragrafo(t: &str, tamanho: f32, r: RectF, cor: Cor) {
    let f = fmt_full(tamanho, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_TEXT_ALIGNMENT_LEADING, true, None);
    unsafe {
        let _ = f.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_NEAR);
    }
    let corrido = t.replace('\n', " ");
    let curto: String = corrido.chars().take(1200).collect();
    text(&curto, &f, r, cor);
}

fn botao_texto(r: RectF, rotulo: &str, cheio: bool, c: &Cores) {
    if cheio {
        fill(r, c.roxo, (r.bottom - r.top) / 2.0);
    } else {
        fill(r, if c.escuro { rgb(255, 255, 255, 0.12) } else { rgb(0, 0, 0, 0.06) }, (r.bottom - r.top) / 2.0);
    }
    let f = fmt_wa(12.5, DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_TEXT_ALIGNMENT_CENTER);
    text(rotulo, &f, r, if cheio { rgb(255, 255, 255, 1.0) } else { c.roxo });
}

fn titulo_grande(t: &str, x0: f32, x1: f32, y: f32, c: &Cores) {
    text(t, &fmt_w(26.0, DWRITE_FONT_WEIGHT_BOLD), rf(x0, y, x1, y + 36.0), c.tinta);
}

fn aviso(t: &str, x0: f32, x1: f32, y: f32, c: &Cores) {
    let f = fmt_wa(14.0, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_TEXT_ALIGNMENT_CENTER);
    text(t, &f, rf(x0, y, x1, y + 60.0), c.cinza);
}

/// a grade de capas; devolve a altura usada
fn grade(v: &[Programa], x0: f32, x1: f32, y: f32, base: f32, c: &Cores) -> f32 {
    const VAO: f32 = 22.0;
    let larg = x1 - x0;
    let colunas = (((larg + VAO) / (156.0 + VAO)).floor() as usize).max(2);
    let lado = (larg - VAO * (colunas - 1) as f32) / colunas as f32;
    let alt = lado + 52.0;
    for (i, p) in v.iter().enumerate() {
        let x = x0 + (i % colunas) as f32 * (lado + VAO);
        let topo = y + (i / colunas) as f32 * alt;
        if topo + alt < BARRA - 40.0 || topo > base {
            continue;
        }
        let r = rf(x, topo, x + lado, topo + lado);
        arte(&p.capa, r, 9.0);
        stroke_rect(r, c.fio, 9.0, 0.5);
        text(&p.titulo, &fmt_w(13.0, DWRITE_FONT_WEIGHT_SEMI_BOLD), rf(x, r.bottom + 5.0, x + lado, r.bottom + 23.0), c.tinta);
        text(&p.autor, &fmt(11.5), rf(x, r.bottom + 23.0, x + lado, r.bottom + 40.0), c.cinza);
        let n = a().cartoes.len();
        a().cartoes.push(p.clone());
        a().hits.push((Alvo::Cartao(n), rf(x, topo.max(BARRA), x + lado, (topo + alt - 6.0).max(BARRA))));
    }
    v.len().div_ceil(colunas) as f32 * alt
}

fn data_curta(t: i64) -> String {
    if t <= 0 {
        return String::new();
    }
    let s = from_min(t / 60);
    idioma::date(&s, idioma::D_SHORT)
}

/// as linhas de episódios; devolve a altura usada. `com_arte`: a capa à esquerda (Episódios Recentes)
fn episodios(v: Vec<Item>, x0: f32, x1: f32, y: f32, base: f32, com_arte: bool, c: &Cores) -> f32 {
    let atual = a().guardados.ultimo.as_ref().map(|u| u.url.clone()).unwrap_or_default();
    let total = v.len() as f32 * LINHA_EP;
    for it in v {
        let i = a().itens.len();
        let topo = y + i as f32 * LINHA_EP;
        a().itens.push(it);
        if topo + LINHA_EP < BARRA || topo > base {
            continue;
        }
        let it = a().itens[i].clone();
        let mut x = x0;
        if com_arte {
            arte(&it.capa, rf(x0, topo + 12.0, x0 + 80.0, topo + 92.0), 7.0);
            x += 96.0;
        }
        let e = &it.ep;
        let quando = data_curta(e.data);
        let cabeca = match (com_arte, quando.is_empty()) {
            (true, false) => format!("{quando} · {}", it.programa),
            (true, true) => it.programa.clone(),
            _ => quando,
        };
        text(&cabeca, &fmt_w(11.0, DWRITE_FONT_WEIGHT_SEMI_BOLD), rf(x, topo + 8.0, x1, topo + 24.0), c.cinza);
        text(&e.titulo, &fmt_w(14.0, DWRITE_FONT_WEIGHT_SEMI_BOLD), rf(x, topo + 24.0, x1, topo + 43.0), c.tinta);
        push_clip(rf(x, topo + 44.0, x1, topo + 76.0));
        paragrafo(&e.descricao, 12.0, rf(x, topo + 44.0, x1, topo + 76.0), c.cinza);
        pop_clip();
        let p = a().guardados.posicao(&e.url).cloned();
        let este = e.url == atual;
        let tocando_este = este && tocando();
        let rotulo = match &p {
            _ if tocando_este => tr("Tocando"),
            Some(p) if p.ouvido => tr("Ouvido"),
            Some(p) if p.segundos > 0 && e.duracao > p.segundos => cf!(tr("Restam %s"), tempo_curto(e.duracao - p.segundos)),
            _ if e.duracao > 0 => tempo_curto(e.duracao),
            _ => tr("Reproduzir"),
        };
        let fr = fmt_w(12.0, DWRITE_FONT_WEIGHT_SEMI_BOLD);
        let w_ = text_w(&fr, &rotulo) + 38.0;
        let pilula = rf(x, topo + 78.0, x + w_, topo + 98.0);
        fill(pilula, if c.escuro { rgb(255, 255, 255, 0.12) } else { rgb(0, 0, 0, 0.06) }, 10.0);
        let m = pt(x + 14.0, topo + 88.0);
        if tocando_este {
            pausa(m, 4.5, c.roxo);
        } else {
            triangulo(m, 4.5, c.roxo);
        }
        text(&rotulo, &fr, rf(x + 26.0, pilula.top, pilula.right, pilula.bottom), c.roxo);
        fill(rf(x, topo + LINHA_EP - 0.5, x1, topo + LINHA_EP), c.fio, 0.0);
        let r = rf(x0, topo.max(BARRA), x1, (topo + LINHA_EP).max(BARRA));
        a().hits.push((Alvo::Episodio(i), r));
    }
    total
}

fn itens_de(f: &Feed) -> Vec<Item> {
    f.episodios.iter().map(|e| Item { ep: e.clone(), programa: f.programa.titulo.clone(), capa: if e.capa.is_empty() { f.programa.capa.clone() } else { e.capa.clone() } }).collect()
}

/// os episódios dos programas seguidos, do mais novo para o mais antigo (os 100 primeiros)
fn recentes() -> Vec<Item> {
    let mut v: Vec<Item> = Vec::new();
    for p in &a().guardados.seguidos {
        if let Some(f) = a().feeds.get(&p.feed) {
            v.extend(itens_de(f).into_iter().take(30));
        }
    }
    v.sort_by_key(|i| std::cmp::Reverse(i.ep.data));
    v.truncate(100);
    v
}

fn pagina(p: &Programa, x0: f32, x1: f32, y: f32, base: f32, c: &Cores) -> f32 {
    let chave = chave_de(p);
    let Some(f) = a().feeds.get(&chave) else {
        titulo_grande(&p.titulo, x0, x1, y, c);
        if a().feeds_falhos.contains(&chave) {
            aviso(&tr("Não foi possível abrir este programa"), x0, x1, y + 80.0, c);
            let m = (x0 + x1) / 2.0;
            let r = rf(m - 70.0, y + 140.0, m + 70.0, y + 168.0);
            botao_texto(r, &tr("Tentar de Novo"), false, c);
            a().hits.push((Alvo::TentarDeNovo, r));
        } else {
            aviso(&tr("Carregando…"), x0, x1, y + 80.0, c);
        }
        return 200.0;
    };
    let meta = f.programa.clone();
    let descricao = f.descricao.clone();
    let itens = itens_de(f);
    let r = rf(x0, y, x0 + 168.0, y + 168.0);
    arte(&meta.capa, r, 10.0);
    stroke_rect(r, c.fio, 10.0, 0.5);
    let x = x0 + 190.0;
    text(&meta.titulo, &fmt_w(24.0, DWRITE_FONT_WEIGHT_BOLD), rf(x, y, x1, y + 34.0), c.tinta);
    text(&meta.autor, &fmt_w(14.0, DWRITE_FONT_WEIGHT_SEMI_BOLD), rf(x, y + 34.0, x1, y + 54.0), c.roxo);
    push_clip(rf(x, y + 60.0, x1, y + 126.0));
    paragrafo(&descricao, 12.5, rf(x, y + 60.0, x1.min(x + 620.0), y + 126.0), c.cinza);
    pop_clip();
    let segue = a().guardados.segue(&meta.feed);
    let b = rf(x, y + 138.0, x + 116.0, y + 166.0);
    botao_texto(b, &tr(if segue { "Seguindo" } else { "Seguir" }), !segue, c);
    a().hits.push((Alvo::Seguir, rf(b.left, b.top.max(BARRA), b.right, b.bottom.max(BARRA))));
    text(&tr("Episódios"), &fmt_w(17.0, DWRITE_FONT_WEIGHT_BOLD), rf(x0, y + 190.0, x1, y + 216.0), c.tinta);
    fill(rf(x0, y + 221.5, x1, y + 222.0), c.fio, 0.0);
    222.0 + episodios(itens, x0, x1, y + 222.0, base, false, c)
}

fn barra_lateral(altura: f32, c: &Cores) {
    fill(rf(0.0, 0.0, LADO, altura), sidebar_color(), 0.0);
    fill(rf(LADO - 0.5, 0.0, LADO, altura), c.fio, 0.0);
    let cr = campo_rect();
    glass_field(cr, c.escuro);
    icon_search(pt(cr.left + 15.0, (cr.top + cr.bottom) / 2.0), c.cinza, 0.85);
    if app2d::s().field.h.0.is_null() {
        text(&tr("Buscar"), &fmt(13.0), rf(cr.left + 28.0, cr.top, cr.right - 8.0, cr.bottom), c.cinza);
    }
    a().hits.push((Alvo::Campo, cr));
    let linha = |y: f32, rotulo: &str, sel: bool, alvo: Alvo, recuo: f32| {
        let r = rf(8.0, y, LADO - 8.0, y + 28.0);
        if sel {
            fill(r, if c.escuro { rgb(255, 255, 255, 0.12) } else { rgb(0, 0, 0, 0.08) }, 6.0);
        }
        text(rotulo, &fmt(13.0), rf(r.left + recuo, y, r.right - 6.0, r.bottom), c.tinta);
        a().hits.push((alvo, r));
    };
    let vista = a().vista.clone();
    let mut y = cr.bottom + 12.0;
    linha(y, &tr("Início"), vista == Vista::Inicio, Alvo::Aba(0), 10.0);
    y += 40.0;
    text(&tr("Biblioteca"), &fmt_w(11.0, DWRITE_FONT_WEIGHT_SEMI_BOLD), rf(18.0, y, LADO, y + 16.0), c.cinza);
    y += 20.0;
    linha(y, &tr_pick("Programas", "Shows"), vista == Vista::Programas, Alvo::Aba(1), 10.0);
    y += 30.0;
    linha(y, &tr("Episódios Recentes"), vista == Vista::Recentes, Alvo::Aba(2), 10.0);
    y += 40.0;
    for (i, p) in a().guardados.seguidos.clone().iter().enumerate() {
        if y + 28.0 > altura - 6.0 {
            break;
        }
        let sel = matches!(&vista, Vista::Programa(x) if x.feed == p.feed);
        linha(y, &p.titulo, sel, Alvo::Seguido(i), 38.0);
        arte(&p.capa, rf(16.0, y + 4.0, 36.0, y + 24.0), 4.0);
        y += 30.0;
    }
}

fn tocador(largura: f32, altura: f32, c: &Cores) {
    let Some(u) = a().guardados.ultimo.clone() else { return };
    let topo = altura - TOCADOR;
    fill(rf(LADO, topo, largura, altura), if c.escuro { rgb(44, 44, 46, 1.0) } else { rgb(248, 248, 250, 1.0) }, 0.0);
    fill(rf(LADO, topo, largura, topo + 0.5), c.fio, 0.0);
    arte(&u.capa, rf(LADO + 14.0, topo + 12.0, LADO + 68.0, topo + 66.0), 6.0);
    let info_fim = (LADO + 300.0).min(LADO + (largura - LADO) * 0.42);
    text(&u.titulo, &fmt_w(12.5, DWRITE_FONT_WEIGHT_SEMI_BOLD), rf(LADO + 80.0, topo + 18.0, info_fim, topo + 37.0), c.tinta);
    let sub = if a().erro_audio { tr("Não foi possível tocar este episódio") } else { u.programa.clone() };
    text(&sub, &fmt(11.5), rf(LADO + 80.0, topo + 39.0, info_fim, topo + 56.0), if a().erro_audio { rgb(255, 59, 48, 1.0) } else { c.cinza });

    let x0 = info_fim + 16.0;
    let x1 = largura - 70.0;
    let meio = (x0 + x1) / 2.0;
    let cy = topo + 26.0;
    salto(pt(meio - 46.0, cy), "15", false, c.tinta);
    a().hits.push((Alvo::Recuar, rf(meio - 62.0, cy - 16.0, meio - 30.0, cy + 16.0)));
    if tocando() {
        pausa(pt(meio, cy), 10.0, c.tinta);
    } else {
        triangulo(pt(meio, cy), 10.0, c.tinta);
    }
    a().hits.push((Alvo::TocarPausar, rf(meio - 18.0, cy - 18.0, meio + 18.0, cy + 18.0)));
    salto(pt(meio + 46.0, cy), "30", true, c.tinta);
    a().hits.push((Alvo::Avancar, rf(meio + 30.0, cy - 16.0, meio + 62.0, cy + 16.0)));

    let d = duracao_atual();
    let p = a().arrastando.map(|f| f as f64 * d).unwrap_or_else(posicao);
    let pequeno = fmt_wa(10.5, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_TEXT_ALIGNMENT_CENTER);
    let ly = topo + 57.0;
    text(&relogio(p), &pequeno, rf(x0, ly - 8.0, x0 + 50.0, ly + 8.0), c.cinza);
    text(&if d > 0.0 { format!("-{}", relogio(d - p)) } else { "--:--".into() }, &pequeno, rf(x1 - 56.0, ly - 8.0, x1, ly + 8.0), c.cinza);
    let trilho = rf(x0 + 58.0, ly - 2.5, x1 - 64.0, ly + 2.5);
    fill(trilho, if c.escuro { rgb(255, 255, 255, 0.18) } else { rgb(0, 0, 0, 0.12) }, 2.5);
    if d > 0.0 && trilho.right > trilho.left {
        let f = (p / d).clamp(0.0, 1.0) as f32;
        let x = trilho.left + (trilho.right - trilho.left) * f;
        fill(rf(trilho.left, trilho.top, x, trilho.bottom), c.roxo, 2.5);
        circle(pt(x, ly), 5.0, c.roxo, true, 0.0);
    }
    a().linha = trilho;
    a().hits.push((Alvo::Linha, rf(trilho.left - 6.0, ly - 9.0, trilho.right + 6.0, ly + 9.0)));

    let vr = rf(largura - 58.0, topo + 27.0, largura - 14.0, topo + 51.0);
    let v = VELOCIDADES[a().velocidade];
    let rotulo = format!("{v}×");
    botao_texto(vr, &if idioma::decimal_comma() { rotulo.replace('.', ",") } else { rotulo }, false, c);
    a().hits.push((Alvo::Velocidade, vr));
}

fn paint() {
    if !begin_paint() {
        return;
    }
    a().hits.clear();
    a().itens.clear();
    a().cartoes.clear();
    let c = cores();
    let sz = size();
    let com_tocador = a().guardados.ultimo.is_some();
    let base = sz.height - if com_tocador { TOCADOR } else { 0.0 };
    clear(if c.escuro { rgb(30, 30, 30, 1.0) } else { rgb(255, 255, 255, 1.0) });

    let (x0, x1) = (LADO + 30.0, sz.width - 30.0);
    push_clip(rf(LADO, BARRA, sz.width, base));
    let y = BARRA + 4.0 - a().scroll;
    let usado = match a().vista.clone() {
        Vista::Inicio => {
            titulo_grande(&tr("Início"), x0, x1, y, &c);
            text(&tr("Os Mais Ouvidos"), &fmt_w(15.0, DWRITE_FONT_WEIGHT_BOLD), rf(x0, y + 40.0, x1, y + 62.0), c.tinta);
            let v = a().paradas.clone();
            if v.is_empty() {
                let falhou = a().paradas_falhou;
                aviso(&tr(if falhou { "Não foi possível carregar. Verifique a internet." } else { "Carregando…" }), x0, x1, y + 130.0, &c);
                if falhou {
                    let m = (x0 + x1) / 2.0;
                    let r = rf(m - 70.0, y + 190.0, m + 70.0, y + 218.0);
                    botao_texto(r, &tr("Tentar de Novo"), false, &c);
                    a().hits.push((Alvo::TentarDeNovo, r));
                }
                260.0
            } else {
                72.0 + grade(&v, x0, x1, y + 72.0, base, &c)
            }
        }
        Vista::Busca(t) => {
            titulo_grande(&cf!(tr("Resultados para “%s”"), t.clone()), x0, x1, y, &c);
            match a().achados.get(&t).cloned() {
                None => {
                    aviso(&tr("Buscando…"), x0, x1, y + 100.0, &c);
                    200.0
                }
                Some(None) => {
                    aviso(&tr("Não foi possível carregar. Verifique a internet."), x0, x1, y + 100.0, &c);
                    200.0
                }
                Some(Some(v)) if v.is_empty() => {
                    aviso(&tr("Nenhum programa encontrado"), x0, x1, y + 100.0, &c);
                    200.0
                }
                Some(Some(v)) => 52.0 + grade(&v, x0, x1, y + 52.0, base, &c),
            }
        }
        Vista::Programas => {
            titulo_grande(&tr_pick("Programas", "Shows"), x0, x1, y, &c);
            let v = a().guardados.seguidos.clone();
            if v.is_empty() {
                aviso(&tr("Os programas que você seguir aparecem aqui"), x0, x1, y + 100.0, &c);
                200.0
            } else {
                52.0 + grade(&v, x0, x1, y + 52.0, base, &c)
            }
        }
        Vista::Recentes => {
            titulo_grande(&tr("Episódios Recentes"), x0, x1, y, &c);
            let v = recentes();
            if v.is_empty() {
                let esperando = a().guardados.seguidos.iter().any(|p| a().pedidos.contains(&p.feed));
                aviso(&tr(if esperando { "Carregando…" } else { "Siga um programa para ver os episódios novos aqui" }), x0, x1, y + 100.0, &c);
                200.0
            } else {
                48.0 + episodios(v, x0, x1, y + 48.0, base, true, &c)
            }
        }
        Vista::Programa(p) => pagina(&p, x0, x1, y + 8.0, base, &c),
    };
    a().altura = usado + 30.0;
    pop_clip();

    // a barra de cima, por cima do que rolou
    fill(rf(LADO, 0.0, sz.width, BARRA), if c.escuro { rgb(30, 30, 30, 1.0) } else { rgb(255, 255, 255, 1.0) }, 0.0);
    if a().scroll > 1.0 {
        fill(rf(LADO, BARRA - 0.5, sz.width, BARRA), c.fio, 0.0);
    }
    a().hits.retain(|(k, r)| !matches!(k, Alvo::Cartao(_) | Alvo::Episodio(_)) || r.bottom > r.top);
    if !a().anteriores.is_empty() {
        let r = rf(LADO + 12.0, 10.0, LADO + 44.0, 42.0);
        glass_button(r, c.escuro, false);
        polyline(&[pt(r.left + 19.0, 20.0), pt(r.left + 13.0, 26.0), pt(r.left + 19.0, 32.0)], c.tinta, 1.8, false);
        bar_button(r);
        a().hits.push((Alvo::Voltar, r));
    }
    barra_lateral(sz.height, &c);
    let inicio = if bar() > 0.0 { 92.0 } else { 16.0 };
    text(&tr("Podcasts"), &fmt_w(13.0, DWRITE_FONT_WEIGHT_BOLD), rf(inicio, 0.0, LADO - 8.0, BARRA), c.tinta);
    tocador(sz.width, sz.height, &c);
    end_paint();
}

fn rolar(d: f32) {
    let sz = size();
    let visivel = sz.height - BARRA - if a().guardados.ultimo.is_some() { TOCADOR } else { 0.0 };
    a().scroll = (a().scroll + d).clamp(0.0, (a().altura - visivel).max(0.0));
}

fn fracao_da_linha(x: f32) -> f32 {
    let l = a().linha;
    ((x - l.left) / (l.right - l.left).max(1.0)).clamp(0.0, 1.0)
}

fn mudar_velocidade() {
    a().velocidade = (a().velocidade + 1) % VELOCIDADES.len();
    aplicar_velocidade();
}
fn aplicar_velocidade() {
    if let Some(s) = sessao() {
        let _ = s.SetPlaybackRate(VELOCIDADES[a().velocidade]);
    }
}

fn clicar(alvo: Alvo, x: f32) {
    match alvo {
        Alvo::Campo => abrir_campo(),
        Alvo::Aba(0) => ir(Vista::Inicio),
        Alvo::Aba(1) => ir(Vista::Programas),
        Alvo::Aba(_) => ir(Vista::Recentes),
        Alvo::Seguido(i) => {
            if let Some(p) = a().guardados.seguidos.get(i).cloned() {
                abrir_programa(p);
            }
        }
        Alvo::Cartao(i) => {
            if let Some(p) = a().cartoes.get(i).cloned() {
                abrir_programa(p);
            }
        }
        Alvo::Voltar => voltar(),
        Alvo::Seguir => {
            if let Vista::Programa(p) = a().vista.clone() {
                if let Some(meta) = a().feeds.get(&chave_de(&p)).map(|f| f.programa.clone()) {
                    a().guardados.alternar(&meta);
                    salvar();
                }
            }
        }
        Alvo::Episodio(i) => tocar(i),
        Alvo::TocarPausar => alternar_tocar(),
        Alvo::Recuar => ir_para(posicao() - 15.0),
        Alvo::Avancar => ir_para(posicao() + 30.0),
        Alvo::Velocidade => mudar_velocidade(),
        Alvo::Linha => {
            if a().carregado && duracao_atual() > 0.0 {
                a().arrastando = Some(fracao_da_linha(x));
                unsafe {
                    SetCapture(wnd());
                }
            }
        }
        Alvo::TentarDeNovo => {
            a().paradas_pedidas = false;
            if let Vista::Programa(p) = a().vista.clone() {
                a().feeds_falhos.remove(&chave_de(&p));
            }
            preparar();
        }
    }
}

/// botão direito num episódio
fn menu_episodio(h: HWND, i: usize, p: POINT) {
    let Some(it) = a().itens.get(i).cloned() else { return };
    let ouvido = a().guardados.posicao(&it.ep.url).is_some_and(|x| x.ouvido);
    unsafe {
        let Ok(m) = CreatePopupMenu() else { return };
        append_menu(m, MF_STRING, 1, &tr("Reproduzir"));
        append_menu(m, MF_STRING, 2, &tr(if ouvido { "Marcar como Não Ouvido" } else { "Marcar como Ouvido" }));
        append_menu(m, MF_STRING, 3, &tr("Copiar Link do Episódio"));
        let r = TrackPopupMenu(m, TPM_RETURNCMD | TPM_RIGHTBUTTON, p.x, p.y, 0, h, None).0;
        let _ = DestroyMenu(m);
        match r {
            1 => tocar(i),
            2 => {
                a().guardados.marcar(&it.ep.url, 0, !ouvido);
                salvar();
            }
            3 => {
                clipboard_set_text(h, &it.ep.url);
            }
            _ => {}
        }
    }
}

extern "system" fn proc_(h: HWND, m: u32, w_: WPARAM, l: LPARAM) -> LRESULT {
    unsafe {
        let ponto = || {
            let s_ = sc();
            (get_x_lparam(l) as f32 / s_, get_y_lparam(l) as f32 / s_)
        };
        match m {
            WM_PAINT => return wm_paint(h, paint),
            WM_ERASEBKGND => return LRESULT(1),
            WM_SIZE => {
                field_close();
                on_size(l);
                return LRESULT(0);
            }
            WM_DPICHANGED => {
                on_dpi(w_, l);
                return LRESULT(0);
            }
            WM_SETTINGCHANGE => {
                invalidate();
                return LRESULT(0);
            }
            WM_GETMINMAXINFO => {
                let mm = &mut *(l.0 as *mut MINMAXINFO);
                let s_ = sc();
                mm.ptMinTrackSize = POINT { x: (860.0 * s_) as i32, y: (520.0 * s_) as i32 };
                return LRESULT(0);
            }
            WM_CTLCOLOREDIT => {
                return field_colors(comum::windows::Win32::Graphics::Gdi::HDC(w_.0 as *mut _), if dark() { colorref(44, 44, 46) } else { colorref(250, 250, 251) });
            }
            WM_FIELDLOST => {
                let fh = app2d::s().field.h;
                if !fh.0.is_null() && GetFocus() != fh {
                    field_close();
                }
                return LRESULT(0);
            }
            WM_LISTA => {
                let (inicio, termo, v) = *Box::from_raw(l.0 as *mut Lista);
                if inicio {
                    a().paradas_falhou = v.is_none();
                    a().paradas = v.unwrap_or_default();
                } else {
                    a().achados.insert(termo, v);
                }
                invalidate();
                return LRESULT(0);
            }
            WM_FEED => {
                let (chave, f) = *Box::from_raw(l.0 as *mut FeedLido);
                a().pedidos.remove(&chave);
                match f {
                    Some((mut meta, descricao, episodios)) => {
                        if meta.feed.is_empty() {
                            meta.feed = chave.clone();
                        }
                        // o seguido mantém o título e a capa em dia
                        if let Some(s) = a().guardados.seguidos.iter_mut().find(|s| s.feed == meta.feed) {
                            if *s != meta && !meta.titulo.is_empty() {
                                *s = meta.clone();
                                salvar();
                            }
                        }
                        a().feeds.insert(chave, Feed { programa: meta, descricao, episodios });
                    }
                    None => {
                        a().feeds_falhos.insert(chave);
                    }
                }
                invalidate();
                return LRESULT(0);
            }
            WM_CAPA => {
                let (chave, bytes) = *Box::from_raw(l.0 as *mut (String, Vec<u8>));
                a().capas.guardar(&chave, bytes);
                invalidate();
                return LRESULT(0);
            }
            WM_MIDIA => {
                match w_.0 {
                    M_ABERTO => {
                        let p = a().guardados.ultimo.as_ref().and_then(|u| a().guardados.posicao(&u.url)).cloned();
                        if let Some(p) = p.filter(|p| !p.ouvido && p.segundos > 3) {
                            ir_para(p.segundos as f64);
                        }
                        aplicar_velocidade();
                    }
                    M_FIM => {
                        if let Some(url) = a().guardados.ultimo.as_ref().map(|u| u.url.clone()) {
                            a().guardados.marcar(&url, 0, true);
                            a().carregado = false;
                            salvar();
                        }
                    }
                    M_FALHOU => {
                        a().erro_audio = true;
                        a().carregado = false;
                    }
                    _ => {}
                }
                invalidate();
                return LRESULT(0);
            }
            WM_TIMER => {
                if w_.0 == TIMER_POSICAO && tocando() {
                    if (posicao() as u32).abs_diff(a().ultima_gravada) >= 10 {
                        anotar();
                    }
                    if !IsIconic(h).as_bool() {
                        invalidate();
                    }
                }
                return LRESULT(0);
            }
            WM_MOUSEWHEEL => {
                field_close();
                rolar(-wheel_delta(w_) / 120.0 * 90.0);
                invalidate();
                return LRESULT(0);
            }
            WM_LBUTTONDOWN => {
                let (x, y) = ponto();
                let alvo = a().hits.iter().rev().find(|(_, r)| in_rect(r, x, y)).map(|(k, _)| *k);
                if !app2d::s().field.h.0.is_null() {
                    field_close();
                }
                if let Some(k) = alvo {
                    clicar(k, x);
                }
                invalidate();
                return LRESULT(0);
            }
            WM_MOUSEMOVE => {
                if a().arrastando.is_some() {
                    a().arrastando = Some(fracao_da_linha(ponto().0));
                    invalidate();
                }
                return LRESULT(0);
            }
            WM_LBUTTONUP => {
                if let Some(f) = a().arrastando.take() {
                    let _ = ReleaseCapture();
                    ir_para(f as f64 * duracao_atual());
                    invalidate();
                }
                return LRESULT(0);
            }
            WM_CAPTURECHANGED => {
                a().arrastando = None;
                return LRESULT(0);
            }
            WM_RBUTTONUP => {
                let (x, y) = ponto();
                let alvo = a().hits.iter().rev().find(|(_, r)| in_rect(r, x, y)).map(|(k, _)| *k);
                if let Some(Alvo::Episodio(i)) = alvo {
                    menu_episodio(h, i, to_screen(h, get_x_lparam(l), get_y_lparam(l)));
                    invalidate();
                }
                return LRESULT(0);
            }
            WM_KEYDOWN => {
                let ctrl = key_down(VK_CONTROL.0);
                let k = w_.0 as u16;
                if ctrl && k == 'F' as u16 {
                    abrir_campo();
                } else if ctrl && k == 'W' as u16 {
                    let _ = PostMessageW(h, WM_CLOSE, WPARAM(0), LPARAM(0));
                } else if (ctrl && k == 'R' as u16) || k == VK_F5.0 {
                    a().paradas_pedidas = false;
                    a().paradas.clear();
                    a().feeds.clear();
                    preparar();
                } else if k == VK_SPACE.0 {
                    alternar_tocar();
                } else if k == VK_LEFT.0 {
                    ir_para(posicao() - 15.0);
                } else if k == VK_RIGHT.0 {
                    ir_para(posicao() + 30.0);
                } else if k == VK_UP.0 || k == VK_DOWN.0 {
                    rolar(if k == VK_UP.0 { -60.0 } else { 60.0 });
                } else if k == VK_PRIOR.0 || k == VK_NEXT.0 {
                    rolar(if k == VK_PRIOR.0 { -400.0 } else { 400.0 });
                } else if k == VK_BACK.0 || k == VK_ESCAPE.0 {
                    voltar();
                }
                invalidate();
                return LRESULT(0);
            }
            WM_DESTROY => {
                anotar();
                PostQuitMessage(0);
                return LRESULT(0);
            }
            _ => {}
        }
        DefWindowProcW(h, m, w_, l)
    }
}

fn main() {
    if !app2d::init() {
        std::process::exit(1);
    }
    // um de cada, como no Mac: dois gravariam o mesmo arquivo
    if !modo_foto() {
        if let Some(h) = find_window("WacOSPodcastsJanela") {
            unsafe {
                if IsIconic(h).as_bool() {
                    let _ = ShowWindow(h, SW_RESTORE);
                }
                let _ = SetForegroundWindow(h);
            }
            return;
        }
    }
    let guardados = Guardados::ler(&read_lines(&data_path("podcasts.txt")), |l| split(l).iter().map(|c| unesc(c)).collect());
    *A.get() = Some(App {
        vista: Vista::Inicio,
        anteriores: Vec::new(),
        paradas: Vec::new(),
        paradas_falhou: false,
        paradas_pedidas: false,
        achados: HashMap::new(),
        feeds: HashMap::new(),
        pedidos: HashSet::new(),
        feeds_falhos: HashSet::new(),
        guardados,
        capas: Capas::default(),
        fila_capas: None,
        player: None,
        carregado: false,
        erro_audio: false,
        velocidade: 0,
        ultima_gravada: 0,
        scroll: 0.0,
        altura: 0.0,
        hits: Vec::new(),
        itens: Vec::new(),
        cartoes: Vec::new(),
        linha: rf(0.0, 0.0, 0.0, 0.0),
        arrastando: None,
    });
    set_bar_wanted(BARRA);
    let Some(h) = create_main("WacOSPodcastsJanela", &tr("Podcasts"), proc_, 1100, 720) else { std::process::exit(1) };
    a().fila_capas = Some(iniciar_capas());
    a().player = if modo_foto() { None } else { criar_player(h).ok() };
    show(h, SW_SHOWNORMAL);
    preparar();
    if let Some(t) = arg_valor("--busca") {
        ir(Vista::Busca(t));
    }
    if let Some(f) = arg_valor("--feed") {
        abrir_programa(Programa { feed: f.clone(), titulo: f, ..Default::default() });
    }
    unsafe {
        SetTimer(h, TIMER_POSICAO, 500, None);
    }
    foto_aguardar(|| !a().pedidos.is_empty() || a().capas.esperando() || (a().paradas_pedidas && a().paradas.is_empty() && !a().paradas_falhou));
    std::process::exit(run());
}
