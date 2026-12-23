//! Bolsa (o Stocks do macOS): listas de ações e índices à esquerda; o gráfico, os números e as notícias da escolhida
//! à direita, e as notícias de negócios. Arrastar no gráfico mede a variação entre dois pontos.
//! Cotações do Yahoo Finance (sem chave; podem atrasar). As listas ficam em %APPDATA%\Shell\bolsa.txt.
//!
//!   WacOSStocks [--foto saida.png]
#![windows_subsystem = "windows"]

mod dados;

use std::collections::HashMap;
use std::sync::atomic::{AtomicU32, Ordering};

use comum::app2d::{self, *};
use comum::windows::Win32::Foundation::*;
use comum::windows::Win32::Graphics::Direct2D::Common::*;
use comum::windows::Win32::Graphics::DirectWrite::*;
use comum::windows::Win32::UI::Input::KeyboardAndMouse::*;
use comum::windows::Win32::UI::WindowsAndMessaging::*;
use comum::*;
use dados::{casas, com_casas, grande, numero, Cotacao, Fundamentos, Noticia};

const BARRA: f32 = 52.0;
const LADO: f32 = 290.0;
const LINHA: f32 = 56.0;
const WM_COTACAO: u32 = WM_APP + 5;
const WM_ACHADOS: u32 = WM_APP + 6;
const WM_NOTICIAS: u32 = WM_APP + 7;
const WM_FUNDAMENTOS: u32 = WM_APP + 8;
/// onde começa a lista na barra lateral: busca, "Notícias de Negócios" e o nome da lista
const TOPO_LISTA: f32 = BARRA + 118.0;
const WM_FIELDLOST: u32 = WM_APP + 77;
const TIMER_ATUALIZAR: usize = 1;
const TIMER_DIGITACAO: usize = 2;
const AGENTE: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) WacOS-Stocks/1.0";
const HOST: &str = "query1.finance.yahoo.com";

/// (rótulo, range, interval)
const PERIODOS: [(&str, &str, &str); 11] = [
    ("1D", "1d", "5m"),
    ("1S", "5d", "15m"),
    ("1M", "1mo", "1d"),
    ("3M", "3mo", "1d"),
    ("6M", "6mo", "1d"),
    ("YTD", "ytd", "1d"),
    ("1A", "1y", "1d"),
    ("2A", "2y", "1wk"),
    ("5A", "5y", "1wk"),
    ("10A", "10y", "1mo"),
    ("Tudo", "max", "1mo"),
];

const PADRAO: [(&str, &str); 8] = [
    ("^DJI", "Dow Jones"),
    ("^GSPC", "S&P 500"),
    ("^IXIC", "Nasdaq"),
    ("AAPL", "Apple"),
    ("MSFT", "Microsoft"),
    ("GOOGL", "Alphabet"),
    ("AMZN", "Amazon"),
    ("NVDA", "NVIDIA"),
];

#[derive(Clone, Copy)]
enum Alvo {
    Item(usize),
    Achado(usize),
    Periodo(usize),
    Busca,
    Grafico,
    Negocios,
    Listas,
    /// o número embaixo do preço na lista: variação, percentual ou valor de mercado
    Selo(usize),
    Noticia(usize),
}

/// (símbolo, período, pedido da busca; None = não veio)
type Chegada = (String, usize, Option<Cotacao>);

#[derive(Default)]
struct App {
    /// (nome da lista, (símbolo, nome)); a primeira é "Meus Símbolos" (nome vazio)
    listas: Vec<(String, Vec<(String, String)>)>,
    atual: usize,
    sel: usize,
    /// 0 variação, 1 percentual, 2 valor de mercado
    selo: u8,
    /// mostrando as notícias de negócios
    negocios: bool,
    /// por símbolo ("" = negócios): quando pediu e o que veio
    noticias: HashMap<String, (i64, Vec<Noticia>)>,
    fundamentos: HashMap<String, Fundamentos>,
    pedidos_f: std::collections::HashSet<String>,
    scroll_dir: f32,
    altura_dir: f32,
    /// x onde começou o arrasto no gráfico
    arrasto: Option<f32>,
    periodo: usize,
    cotacoes: HashMap<(String, usize), Cotacao>,
    falhou: bool,
    carregando: u32,
    digitado: String,
    achados: Vec<(String, String, String)>,
    scroll: f32,
    /// x do ponteiro sobre o gráfico
    mira: Option<f32>,
    grafico: RectF,
    hits: Vec<(Alvo, RectF)>,
}
static A: Global<Option<App>> = Global::new(None);
fn a() -> &'static mut App {
    A.get().as_mut().unwrap()
}
static PEDIDO_BUSCA: AtomicU32 = AtomicU32::new(0);

fn lista() -> &'static mut Vec<(String, String)> {
    let s = a();
    &mut s.listas[s.atual].1
}
fn nome_da_lista(i: usize) -> String {
    match a().listas.get(i) {
        Some((n, _)) if !n.is_empty() => n.clone(),
        _ => tr("Meus Símbolos"),
    }
}

fn enviar<T>(h: usize, m: u32, w_: usize, v: T) {
    let p = Box::into_raw(Box::new(v));
    unsafe {
        if PostMessageW(HWND(h as *mut _), m, WPARAM(w_), LPARAM(p as isize)).is_err() {
            drop(Box::from_raw(p));
        }
    }
}

/// pede as cotações (uma thread só, em fila: o serviço recusa rajadas)
fn pedir(pedidos: Vec<(String, usize)>) {
    if pedidos.is_empty() {
        return;
    }
    a().carregando += pedidos.len() as u32;
    let h = wnd().0 as usize;
    std::thread::spawn(move || {
        for (s, p) in pedidos {
            let caminho = format!("/v8/finance/chart/{}?range={}&interval={}", rede::url_encode(&s), PERIODOS[p].1, PERIODOS[p].2);
            let c = rede::get(HOST, &caminho, AGENTE, 4 << 20).and_then(|b| dados::cotacao(&String::from_utf8_lossy(&b)));
            enviar::<Chegada>(h, WM_COTACAO, 0, (s, p, c));
        }
    });
}

/// a lista toda (1D, para os preços e os minigráficos) e o gráfico da escolhida
fn atualizar() {
    if a().carregando > 0 {
        return;
    }
    let mut v: Vec<(String, usize)> = lista().iter().map(|(s, _)| (s.clone(), 0)).collect();
    if a().periodo != 0 {
        if let Some((s, _)) = lista().get(a().sel) {
            v.insert(0, (s.clone(), a().periodo));
        }
    }
    pedir(v);
}

fn pedir_escolhida() {
    let Some((s, _)) = lista().get(a().sel) else { return };
    let chave = (s.clone(), a().periodo);
    if !a().cotacoes.contains_key(&chave) {
        pedir(vec![chave]);
    }
}

fn salvar() {
    if modo_foto() {
        return;
    }
    let s = a();
    let mut v = vec!["# Bolsa do WacOS: S símbolo nome; L começa outra lista".to_string(), format!("A\t{}", s.atual), format!("B\t{}", s.selo)];
    for (i, (nome, itens)) in s.listas.iter().enumerate() {
        if i > 0 {
            v.push(format!("L\t{}", esc(nome)));
        }
        v.extend(itens.iter().map(|(s, n)| format!("S\t{s}\t{}", esc(n))));
    }
    write_lines(&data_path("bolsa.txt"), &v);
}

fn carregar() {
    let linhas = read_lines(&data_path("bolsa.txt"));
    let s_ = a();
    s_.listas = vec![(String::new(), Vec::new())];
    if linhas.is_empty() {
        s_.listas[0].1 = PADRAO.iter().map(|(s, n)| (s.to_string(), n.to_string())).collect();
        return;
    }
    let mut atual = 0;
    for l in &linhas {
        let f = split(l);
        match f.first().map(String::as_str) {
            Some("A") => atual = f.get(1).and_then(|x| x.parse().ok()).unwrap_or(0),
            Some("B") => s_.selo = f.get(1).and_then(|x| x.parse().ok()).unwrap_or(0).min(2),
            Some("L") => s_.listas.push((f.get(1).map(|x| unesc(x)).unwrap_or_default(), Vec::new())),
            Some("S") if f.len() >= 3 && dados::simbolo_ok(&f[1]) => {
                if let Some(x) = s_.listas.last_mut() {
                    x.1.push((f[1].clone(), unesc(&f[2])));
                }
            }
            _ => {}
        }
    }
    s_.atual = atual.min(s_.listas.len() - 1);
}

/// as notícias de um símbolo ("" = negócios), se não vieram há pouco
fn pedir_noticias(s: String) {
    let agora = agora_unix() as i64;
    if a().noticias.get(&s).is_some_and(|x| agora - x.0 < 900) {
        return;
    }
    let antigas = a().noticias.remove(&s).map(|x| x.1).unwrap_or_default();
    a().noticias.insert(s.clone(), (agora, antigas));
    let h = wnd().0 as usize;
    std::thread::spawn(move || {
        let q = if s.is_empty() { "stock market" } else { &s };
        let caminho = format!("/v1/finance/search?quotesCount=0&newsCount=20&q={}", rede::url_encode(q));
        let v = rede::get(HOST, &caminho, AGENTE, 1 << 20).map(|b| dados::noticias(&String::from_utf8_lossy(&b))).unwrap_or_default();
        enviar(h, WM_NOTICIAS, 0, (s, v));
    });
}

/// valor de mercado e lucro (índices e moedas não têm)
fn pedir_fundamentos(simbolos: Vec<String>) {
    let v: Vec<String> = simbolos.into_iter().filter(|s| !s.starts_with('^') && !s.contains('=') && a().pedidos_f.insert(s.clone())).collect();
    if v.is_empty() {
        return;
    }
    let h = wnd().0 as usize;
    std::thread::spawn(move || {
        let agora = agora_unix() as i64;
        for s in v {
            let caminho = format!(
                "/ws/fundamentals-timeseries/v1/finance/timeseries/{id}?symbol={id}&type=trailingMarketCap,trailingPeRatio,trailingDilutedEPS&period1={}&period2={agora}",
                agora - 2 * 365 * 86400,
                id = rede::url_encode(&s)
            );
            let f = rede::get(HOST, &caminho, AGENTE, 1 << 20).and_then(|b| dados::fundamentos(&String::from_utf8_lossy(&b)));
            enviar(h, WM_FUNDAMENTOS, 0, (s, f.unwrap_or_default()));
        }
    });
}

/// o que a escolhida precisa: cotação, números e notícias
fn pedir_tudo() {
    if a().negocios {
        pedir_noticias(String::new());
        return;
    }
    pedir_escolhida();
    if let Some((s, _)) = lista().get(a().sel).cloned() {
        pedir_fundamentos(vec![s.clone()]);
        pedir_noticias(s);
    }
    if a().selo == 2 {
        pedir_fundamentos(lista().iter().map(|x| x.0.clone()).collect());
    }
}

fn escolher(i: usize) {
    a().sel = i;
    a().negocios = false;
    a().scroll_dir = 0.0;
    pedir_tudo();
}

fn trocar_lista(i: usize) {
    a().atual = i.min(a().listas.len() - 1);
    a().scroll = 0.0;
    escolher(0);
    salvar();
    a().carregando = 0;
    atualizar();
}

static NOVA_LISTA: AtomicU32 = AtomicU32::new(0);

/// campo sobre o nome da lista, para criar ou renomear
fn nomear_lista(nova: bool) {
    let r = lista_rect();
    let atual = if nova { String::new() } else { nome_da_lista(a().atual) };
    NOVA_LISTA.store(nova as u32, Ordering::SeqCst);
    field_open(rf(r.left + 8.0, r.top, r.right - 8.0, r.bottom), &atual, 13.0, true, |t, key| {
        if key != 13 || t.trim().is_empty() {
            return;
        }
        if NOVA_LISTA.load(Ordering::SeqCst) == 1 {
            a().listas.push((t.trim().to_string(), Vec::new()));
            trocar_lista(a().listas.len() - 1);
        } else if a().atual > 0 {
            let i = a().atual;
            a().listas[i].0 = t.trim().to_string();
            salvar();
        }
    });
}

fn menu_listas(p: POINT) {
    let escolha = unsafe {
        let Ok(m) = CreatePopupMenu() else { return };
        for i in 0..a().listas.len() {
            append_menu(m, if i == a().atual { MF_CHECKED } else { MF_STRING }, 100 + i, &nome_da_lista(i));
        }
        append_menu(m, MF_SEPARATOR, 0, "");
        append_menu(m, MF_STRING, 1, &tr("Nova Lista"));
        if a().atual > 0 {
            append_menu(m, MF_STRING, 2, &tr("Renomear Lista"));
            append_menu(m, MF_STRING, 3, &tr("Apagar Lista"));
        }
        let r = TrackPopupMenu(m, TPM_RETURNCMD | TPM_RIGHTBUTTON, p.x, p.y, 0, wnd(), None).0 as usize;
        let _ = DestroyMenu(m);
        r
    };
    match escolha {
        1 => nomear_lista(true),
        2 => nomear_lista(false),
        3 if a().atual > 0 => {
            a().listas.remove(a().atual);
            trocar_lista(0);
        }
        100.. => trocar_lista(escolha - 100),
        _ => {}
    }
}

fn adicionar(i: usize) {
    let Some((s, n, _)) = a().achados.get(i).cloned() else { return };
    match lista().iter().position(|x| x.0 == s) {
        Some(j) => a().sel = j,
        None => {
            lista().push((s, n));
            a().sel = lista().len() - 1;
            salvar();
        }
    }
    a().achados.clear();
    a().digitado.clear();
    a().scroll = (a().sel as f32 * LINHA - 200.0).max(0.0);
    let s = lista()[a().sel].0.clone();
    a().negocios = false;
    let mut v = vec![(s.clone(), 0)];
    if a().periodo != 0 {
        v.push((s, a().periodo));
    }
    pedir(v);
    pedir_tudo();
}

fn remover(i: usize) {
    if i >= lista().len() {
        return;
    }
    lista().remove(i);
    if a().sel >= i && a().sel > 0 {
        a().sel -= 1;
    }
    salvar();
    pedir_tudo();
}

fn virgula() -> bool {
    // o separador decimal do idioma do WacOS
    !matches!(idioma::code().split(['-', '_']).next(), Some("en" | "ja" | "zh" | "ko" | "ar"))
}

fn sinal(v: f64, casas: usize) -> String {
    let t = com_casas(v, casas, virgula());
    if v > 0.0 {
        format!("+{t}")
    } else {
        t
    }
}

fn cor_de(v: f64) -> Cor {
    if v < 0.0 {
        rgb(255, 59, 48, 1.0)
    } else {
        rgb(40, 180, 80, 1.0)
    }
}

fn tracejado(r: RectF, y: f32, cor: Cor) {
    let mut x = r.left;
    while x < r.right {
        line(pt(x, y), pt((x + 3.0).min(r.right), y), Cor { a: 0.7, ..cor }, 0.8);
        x += 6.0;
    }
}

/// o traçado dos pontos dentro de `r`; `base` entra na escala (a linha do fechamento anterior)
fn curva(pontos: &[(i64, f64)], base: Option<f64>, r: RectF, cor: Cor, larg: f32, preencher: bool) -> Option<(f64, f64)> {
    if pontos.len() < 2 {
        return None;
    }
    let mut min = base.unwrap_or(f64::MAX);
    let mut max = base.unwrap_or(f64::MIN);
    for p in pontos {
        min = min.min(p.1);
        max = max.max(p.1);
    }
    if max - min < 1e-9 {
        max += 1.0;
        min -= 1.0;
    }
    let y = |v: f64| r.bottom - ((v - min) / (max - min)) as f32 * (r.bottom - r.top);
    let n = (pontos.len() - 1) as f32;
    let v: Vec<Ponto> = pontos.iter().enumerate().map(|(i, p)| pt(r.left + (r.right - r.left) * i as f32 / n, y(p.1))).collect();
    if preencher {
        unsafe {
            if let Ok(g) = d2d().CreatePathGeometry() {
                if let Ok(s) = g.Open() {
                    s.BeginFigure(pt(r.left, r.bottom), D2D1_FIGURE_BEGIN_FILLED);
                    s.AddLines(&v);
                    s.AddLine(pt(r.right, r.bottom));
                    s.EndFigure(D2D1_FIGURE_END_CLOSED);
                    let _ = s.Close();
                    let claro = Cor { a: 0.25, ..cor };
                    let nada = Cor { a: 0.0, ..cor };
                    if let Some(b) = linear(rt(), &[(0.0, claro), (1.0, nada)], pt(0.0, r.top), pt(0.0, r.bottom)) {
                        rt().FillGeometry(&g, &b, None);
                    }
                }
            }
        }
    }
    polyline(&v, cor, larg, false);
    Some((min, max))
}

fn quando(t: i64, periodo: usize) -> String {
    let s = from_min(t / 60);
    let mes = month_name(s.wMonth as i32);
    let mes: String = mes.chars().take(3).collect();
    match periodo {
        0 => format!("{:02}:{:02}", s.wHour, s.wMinute),
        1 => format!("{} {mes}, {:02}:{:02}", s.wDay, s.wHour, s.wMinute),
        _ => format!("{} {mes} {}", s.wDay, s.wYear),
    }
}

/// "há 3 h"
fn ha(t: i64) -> String {
    let s = (agora_unix() as i64 - t).max(0);
    let (n, molde) = if s < 3600 {
        (s / 60, tr("há {n} min"))
    } else if s < 86400 {
        (s / 3600, tr("há {n} h"))
    } else {
        (s / 86400, tr("há {n} d"))
    };
    molde.replace("{n}", &n.to_string())
}

fn texto_do_campo() -> Option<String> {
    let h = app2d::s().field.h;
    if h.0.is_null() {
        return None;
    }
    unsafe {
        let mut b = [0u16; 128];
        let n = GetWindowTextW(h, &mut b);
        Some(from_w(&b[..n.max(0) as usize]))
    }
}

fn buscar(q: String) {
    let pedido = PEDIDO_BUSCA.fetch_add(1, Ordering::SeqCst) + 1;
    if q.trim().is_empty() {
        a().achados.clear();
        invalidate();
        return;
    }
    let h = wnd().0 as usize;
    std::thread::spawn(move || {
        let caminho = format!("/v1/finance/search?quotesCount=10&newsCount=0&q={}", rede::url_encode(q.trim()));
        let v = rede::get(HOST, &caminho, AGENTE, 1 << 20).map(|b| dados::busca(&String::from_utf8_lossy(&b))).unwrap_or_default();
        enviar(h, WM_ACHADOS, pedido as usize, v);
    });
}

fn campo_rect() -> RectF {
    rf(10.0, BARRA, LADO - 10.0, BARRA + 32.0)
}

fn negocios_rect() -> RectF {
    rf(8.0, BARRA + 40.0, LADO - 8.0, BARRA + 86.0)
}
fn lista_rect() -> RectF {
    rf(8.0, BARRA + 90.0, LADO - 8.0, TOPO_LISTA - 2.0)
}

/// os cartões de notícias em duas colunas a partir de `y`; devolve onde acabaram
fn cartoes(chave: &str, x0: f32, x1: f32, mut y: f32, dark: bool, tinta: Cor, cinza: Cor) -> f32 {
    let Some((_, v)) = a().noticias.get(chave) else { return y };
    let titulo_f = fmt_full(12.5, DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_TEXT_ALIGNMENT_LEADING, true, None);
    let fonte_f = fmt_w(10.5, DWRITE_FONT_WEIGHT_BOLD);
    unsafe {
        let _ = titulo_f.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_NEAR);
    }
    let w = (x1 - x0 - 10.0) / 2.0;
    for (i, n) in v.iter().enumerate() {
        let x = x0 + (i % 2) as f32 * (w + 10.0);
        let r = rf(x, y, x + w, y + 80.0);
        if r.bottom > BARRA && r.top < size().height {
            fill(r, if dark { rgb(44, 44, 46, 1.0) } else { rgb(245, 245, 247, 1.0) }, 10.0);
            text(&n.fonte, &fonte_f, rf(r.left + 10.0, r.top + 6.0, r.right - 10.0, r.top + 22.0), tinta);
            text(&n.titulo, &titulo_f, rf(r.left + 10.0, r.top + 24.0, r.right - 10.0, r.top + 58.0), tinta);
            if n.quando > 0 {
                text(&ha(n.quando), &fmt(10.0), rf(r.left + 10.0, r.top + 61.0, r.right - 10.0, r.top + 76.0), cinza);
            }
            a().hits.push((Alvo::Noticia(i), rf(r.left, r.top.max(BARRA), r.right, r.bottom)));
        }
        if i % 2 == 1 || i + 1 == v.len() {
            y += 90.0;
        }
    }
    y
}

fn abrir_campo() {
    let r = campo_rect();
    let q = a().digitado.clone();
    field_open(rf(r.left + 30.0, r.top, r.right - 10.0, r.bottom), &q, 13.0, false, |t, key| {
        unsafe {
            let _ = KillTimer(wnd(), TIMER_DIGITACAO);
        }
        if key == VK_ESCAPE.0 as i32 {
            a().digitado.clear();
            a().achados.clear();
        } else {
            a().digitado = t.clone();
            if key == 13 {
                if a().achados.is_empty() {
                    buscar(t);
                } else {
                    adicionar(0);
                }
            }
        }
    });
    unsafe {
        SetTimer(wnd(), TIMER_DIGITACAO, 350, None);
    }
}

fn paint() {
    if !begin_paint() {
        return;
    }
    a().hits.clear();
    let dark = dark();
    let sz = size();
    let tinta = if dark { rgb(245, 245, 247, 1.0) } else { rgb(29, 29, 31, 1.0) };
    let cinza = if dark { rgb(152, 152, 157, 1.0) } else { rgb(120, 120, 128, 1.0) };
    let fio = if dark { rgb(255, 255, 255, 0.10) } else { rgb(0, 0, 0, 0.10) };
    let branco = rgb(255, 255, 255, 1.0);
    clear(if dark { rgb(30, 30, 30, 1.0) } else { rgb(255, 255, 255, 1.0) });
    fill(rf(0.0, 0.0, LADO, sz.height), sidebar_color(), 0.0);
    fill(rf(LADO - 0.5, 0.0, LADO, sz.height), fio, 0.0);

    let nome_f = fmt_w(14.0, DWRITE_FONT_WEIGHT_BOLD);
    let sub_f = fmt(11.5);
    let preco_f = fmt_wa(13.5, DWRITE_FONT_WEIGHT_BOLD, DWRITE_TEXT_ALIGNMENT_TRAILING);
    let pct_f = fmt_wa(11.0, DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_TEXT_ALIGNMENT_CENTER);
    let topo = if a().achados.is_empty() { TOPO_LISTA } else { BARRA + 40.0 };
    if a().achados.is_empty() {
        let r = negocios_rect();
        if a().negocios {
            fill(r, if dark { rgb(255, 255, 255, 0.12) } else { rgb(0, 0, 0, 0.08) }, 8.0);
        }
        text(&tr("Notícias de Negócios"), &nome_f, rf(r.left + 8.0, r.top + 5.0, r.right, r.top + 24.0), tinta);
        text(&tr("Do Yahoo Finance"), &sub_f, rf(r.left + 8.0, r.top + 24.0, r.right, r.top + 41.0), cinza);
        a().hits.push((Alvo::Negocios, r));
        let r = lista_rect();
        if app2d::s().field.h.0.is_null() {
            let nome = format!("{}  ⌄", nome_da_lista(a().atual));
            text(&nome, &fmt_w(13.0, DWRITE_FONT_WEIGHT_BOLD), rf(r.left + 8.0, r.top, r.right, r.bottom), tinta);
        }
        a().hits.push((Alvo::Listas, r));
    }
    push_clip(rf(0.0, topo, LADO, sz.height));
    if a().achados.is_empty() {
        let mut y = topo - a().scroll;
        for (i, (s, n)) in lista().iter().enumerate() {
            if y + LINHA > topo && y < sz.height {
                let r = rf(8.0, y, LADO - 8.0, y + LINHA - 2.0);
                let sel = i == a().sel && !a().negocios;
                if sel {
                    fill(r, if dark { rgb(255, 255, 255, 0.12) } else { rgb(0, 0, 0, 0.08) }, 8.0);
                }
                if !sel {
                    fill(rf(r.left + 8.0, y + LINHA - 1.5, r.right - 8.0, y + LINHA - 1.0), fio, 0.0);
                }
                text(s, &nome_f, rf(r.left + 8.0, y + 8.0, r.left + 118.0, y + 28.0), tinta);
                text(n, &sub_f, rf(r.left + 8.0, y + 29.0, r.left + 118.0, y + 47.0), cinza);
                match a().cotacoes.get(&(s.clone(), 0)) {
                    Some(c) => {
                        let cor = cor_de(c.variacao());
                        let g = rf(r.left + 122.0, y + 14.0, r.left + 180.0, y + 40.0);
                        if let Some((min, max)) = curva(&c.pontos, Some(c.anterior), g, cor, 1.2, true) {
                            // o fechamento anterior, tracejado
                            tracejado(g, g.bottom - ((c.anterior - min) / (max - min)) as f32 * (g.bottom - g.top), cor);
                        }
                        text(&numero(c.preco, virgula()), &preco_f, rf(r.right - 86.0, y + 8.0, r.right - 8.0, y + 28.0), tinta);
                        let pr = rf(r.right - 74.0, y + 30.0, r.right - 8.0, y + 47.0);
                        fill(pr, cor, 4.0);
                        let selo = match a().selo {
                            0 => sinal(c.variacao(), casas(c.preco)),
                            1 => format!("{}%", sinal(c.percentual(), 2)),
                            _ => a().fundamentos.get(s).and_then(|f| f.valor_mercado).map(|v| grande(v, virgula())).unwrap_or_else(|| sinal(c.variacao(), casas(c.preco))),
                        };
                        text(&selo, &pct_f, pr, branco);
                    }
                    None => text("—", &preco_f, rf(r.right - 86.0, y + 8.0, r.right - 8.0, y + 28.0), cinza),
                }
                a().hits.push((Alvo::Item(i), rf(r.left, r.top.max(topo), r.right, r.bottom)));
                // por cima do item: clicar no selo troca o que ele mostra
                a().hits.push((Alvo::Selo(i), rf(r.right - 74.0, (y + 30.0).max(topo), r.right - 8.0, y + 47.0)));
            }
            y += LINHA;
        }
        if lista().is_empty() {
            let c = fmt_wa(13.0, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_TEXT_ALIGNMENT_CENTER);
            text(&tr("Busque para adicionar"), &c, rf(0.0, topo, LADO, topo + 80.0), cinza);
        }
    } else {
        let mut y = topo;
        for (i, (s, n, onde)) in a().achados.iter().enumerate() {
            let r = rf(8.0, y, LADO - 8.0, y + LINHA - 2.0);
            text(s, &nome_f, rf(r.left + 8.0, y + 8.0, r.left + 110.0, y + 28.0), tinta);
            text(onde, &sub_f, rf(r.left + 112.0, y + 8.0, r.right - 8.0, y + 28.0), cinza);
            text(n, &sub_f, rf(r.left + 8.0, y + 29.0, r.right - 8.0, y + 47.0), cinza);
            fill(rf(r.left + 8.0, r.bottom, r.right - 8.0, r.bottom + 0.5), fio, 0.0);
            a().hits.push((Alvo::Achado(i), r));
            y += LINHA;
        }
    }
    pop_clip();
    let cr = campo_rect();
    glass_field(cr, dark);
    icon_search(pt(cr.left + 16.0, (cr.top + cr.bottom) / 2.0), cinza, 0.9);
    if app2d::s().field.h.0.is_null() {
        let q = a().digitado.clone();
        text(&if q.is_empty() { tr("Buscar") } else { q.clone() }, &fmt(13.0), rf(cr.left + 30.0, cr.top, cr.right - 8.0, cr.bottom), if q.is_empty() { cinza } else { tinta });
    }
    a().hits.push((Alvo::Busca, cr));

    // a direita rola: o que não cabe (as notícias) fica embaixo
    let (x0, x1) = (LADO + 28.0, sz.width - 28.0);
    push_clip(rf(LADO, BARRA - 10.0, sz.width, sz.height));
    let fim = if a().negocios {
        let y = BARRA - a().scroll_dir;
        text(&tr("Notícias de Negócios"), &fmt_w(24.0, DWRITE_FONT_WEIGHT_BOLD), rf(x0, y - 8.0, x1, y + 28.0), tinta);
        if a().noticias.get("").map_or(true, |x| x.1.is_empty()) {
            text(&tr("Carregando…"), &fmt(13.0), rf(x0, y + 40.0, x1, y + 60.0), cinza);
        }
        cartoes("", x0, x1, y + 40.0, dark, tinta, cinza)
    } else {
        direita(x0, x1, sz.height, dark, tinta, cinza, fio)
    };
    pop_clip();
    a().altura_dir = fim + a().scroll_dir;
    end_paint();
}

/// a escolhida; devolve onde o conteúdo acabou
fn direita(x0: f32, x1: f32, altura: f32, dark: bool, tinta: Cor, cinza: Cor, fio: Cor) -> f32 {
    let sub_f = fmt(11.5);
    let centro = fmt_wa(14.0, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_TEXT_ALIGNMENT_CENTER);
    let Some((s, n)) = lista().get(a().sel).cloned() else { return 0.0 };
    let periodo = a().periodo;
    let c = a().cotacoes.get(&(s.clone(), periodo)).cloned();
    let dia = a().cotacoes.get(&(s.clone(), 0)).cloned();
    let mut y = BARRA - 8.0 - a().scroll_dir;
    let grande_f = fmt_w(26.0, DWRITE_FONT_WEIGHT_BOLD);
    let sw = text_w(&grande_f, &s);
    let nome = dia.as_ref().or(c.as_ref()).map(|c| c.nome.clone()).unwrap_or_else(|| n.clone());
    text(&s, &grande_f, rf(x0, y, x1, y + 36.0), tinta);
    text(&nome, &fmt_w(15.0, DWRITE_FONT_WEIGHT_SEMI_BOLD), rf(x0 + sw + 12.0, y + 6.0, x1 - 170.0, y + 36.0), cinza);
    if let Some(d) = dia.as_ref().or(c.as_ref()) {
        text(&format!("{} · {}", d.bolsa, d.moeda), &sub_f, rf(x0, y + 36.0, x1, y + 54.0), cinza);
        let dir = fmt_wa(14.0, DWRITE_FONT_WEIGHT_BOLD, DWRITE_TEXT_ALIGNMENT_TRAILING);
        text(&numero(d.preco, virgula()), &dir, rf(x1 - 170.0, y + 4.0, x1, y + 24.0), tinta);
        if let Some(c) = &c {
            // no período escolhido: contra o começo dele
            text(&format!("{} ({}%)", sinal(c.variacao(), casas(c.preco)), sinal(c.percentual(), 2)), &fmt_wa(12.5, DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_TEXT_ALIGNMENT_TRAILING), rf(x1 - 170.0, y + 24.0, x1, y + 44.0), cor_de(c.variacao()));
        }
    }
    y += 62.0;
    fill(rf(x0, y, x1, y + 0.5), fio, 0.0);
    y += 10.0;

    let larg = ((x1 - x0) / PERIODOS.len() as f32).min(58.0);
    let per_f = fmt_wa(12.0, DWRITE_FONT_WEIGHT_BOLD, DWRITE_TEXT_ALIGNMENT_CENTER);
    for (i, (rotulo, ..)) in PERIODOS.iter().enumerate() {
        let r = rf(x0 + i as f32 * larg + 2.0, y, x0 + (i + 1) as f32 * larg - 2.0, y + 24.0);
        if i == periodo {
            // a pílula branca com a sombra fina em volta
            if !dark {
                fill(rf(r.left - 1.0, r.top, r.right + 1.0, r.bottom + 2.0), rgb(0, 0, 0, 0.08), 8.0);
                fill(rf(r.left - 0.5, r.top - 0.5, r.right + 0.5, r.bottom + 0.5), rgb(0, 0, 0, 0.08), 7.0);
            }
            fill(r, if dark { rgb(99, 99, 102, 1.0) } else { rgb(255, 255, 255, 1.0) }, 7.0);
        }
        text(&tr(rotulo), &per_f, r, tinta);
        a().hits.push((Alvo::Periodo(i), r));
    }
    y += 34.0;

    let g = rf(x0, y, x1, y + (altura - 350.0).max(180.0));
    a().grafico = g;
    match &c {
        Some(c) if c.pontos.len() >= 2 => {
            let cor = cor_de(c.variacao());
            let base = (periodo == 0).then_some(c.anterior);
            if let Some((min, max)) = curva(&c.pontos, base, g, cor, 1.8, true) {
                let eixo = fmt_wa(10.5, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_TEXT_ALIGNMENT_TRAILING);
                // a grade, com os números dentro do gráfico; inteiros quando há folga entre eles
                let inteiros = max - min >= 6.0;
                for k in 0..=3 {
                    let f = k as f32 / 3.0;
                    let yy = g.bottom - f * (g.bottom - g.top);
                    fill(rf(g.left, yy, g.right, yy + 0.5), fio, 0.0);
                    let v = min + (max - min) * f as f64;
                    let t_ = if inteiros { format!("{:.0}", v) } else { numero(v, virgula()) };
                    // o número de cima fica por baixo da linha, para não encostar no seletor
                    let topo = if k == 3 { yy + 1.0 } else { yy - 16.0 };
                    text(&t_, &eixo, rf(g.right - 90.0, topo, g.right - 2.0, topo + 15.0), cinza);
                }
                for k in 0..=4 {
                    let xx = g.left + (g.right - g.left) * k as f32 / 4.0;
                    fill(rf(xx - 0.25, g.top, xx + 0.25, g.bottom + 18.0), fio, 0.0);
                }
                let maior = c.volumes.iter().cloned().fold(0.0f64, f64::max);
                if maior > 0.0 && c.volumes.len() > 1 {
                    let passo = (g.right - g.left) / c.volumes.len() as f32;
                    for (k, v) in c.volumes.iter().enumerate() {
                        let h_ = (v / maior) as f32 * 20.0;
                        let xx = g.left + k as f32 * passo;
                        fill(rf(xx, g.bottom + 42.0 - h_, xx + (passo * 0.65).max(1.0), g.bottom + 42.0), rgb(142, 142, 147, 0.55), 0.0);
                    }
                }
                if let Some(b) = base {
                    let yy = g.bottom - ((b - min) / (max - min)) as f32 * (g.bottom - g.top);
                    let mut x = g.left;
                    while x < g.right {
                        line(pt(x, yy), pt((x + 3.0).min(g.right), yy), cinza, 1.0);
                        x += 7.0;
                    }
                }
                let n = c.pontos.len() - 1;
                let p0 = fmt(10.5);
                for k in 0..4 {
                    let xx = g.left + (g.right - g.left) * k as f32 / 4.0;
                    text(&quando(c.pontos[n * k / 4].0, periodo), &p0, rf(xx + 4.0, g.bottom + 2.0, xx + (g.right - g.left) / 4.0, g.bottom + 18.0), cinza);
                }
                let indice = |x: f32| (((x - g.left) / (g.right - g.left) * n as f32).round().max(0.0) as usize).min(n);
                let trecho = a().arrasto.zip(a().mira).map(|(x, y)| (indice(x.min(y)), indice(x.max(y)))).filter(|(i, j)| i < j);
                if let Some((i, j)) = trecho {
                    // a variação entre os dois pontos
                    let ((ta, va), (tb, vb)) = (c.pontos[i], c.pontos[j]);
                    for (k, v) in [(i, va), (j, vb)] {
                        let px = g.left + (g.right - g.left) * k as f32 / n as f32;
                        let py = g.bottom - ((v - min) / (max - min)) as f32 * (g.bottom - g.top);
                        line(pt(px, g.top), pt(px, g.bottom), cor_de(vb - va), 1.0);
                        circle(pt(px, py), 4.5, cor_de(vb - va), true, 0.0);
                    }
                    let pct = if va == 0.0 { 0.0 } else { (vb - va) / va * 100.0 };
                    let t_ = format!("{}  ({}%)  ·  {} – {}", sinal(vb - va, casas(va)), sinal(pct, 2), quando(ta, periodo), quando(tb, periodo));
                    let tf = fmt_wa(11.5, DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_TEXT_ALIGNMENT_CENTER);
                    let lr = rf(g.left, g.top - 8.0, g.right, g.top + 14.0);
                    fill(lr, if dark { rgb(70, 70, 74, 1.0) } else { rgb(235, 235, 238, 1.0) }, 6.0);
                    text(&t_, &tf, lr, cor_de(vb - va));
                } else if let Some(mx) = a().mira {
                    let i = indice(mx);
                    let (t, v) = c.pontos[i];
                    let px = g.left + (g.right - g.left) * i as f32 / n as f32;
                    let py = g.bottom - ((v - min) / (max - min)) as f32 * (g.bottom - g.top);
                    line(pt(px, g.top), pt(px, g.bottom), cinza, 1.0);
                    circle(pt(px, py), 4.0, cor, true, 0.0);
                    let t_ = format!("{}  ·  {}", quando(t, periodo), numero(v, virgula()));
                    let tf = fmt_wa(11.5, DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_TEXT_ALIGNMENT_CENTER);
                    let lw = text_w(&tf, &t_) + 16.0;
                    let lx = (px - lw / 2.0).clamp(g.left, (g.right - lw).max(g.left));
                    let lr = rf(lx, g.top - 8.0, lx + lw, g.top + 14.0);
                    fill(lr, if dark { rgb(70, 70, 74, 1.0) } else { rgb(235, 235, 238, 1.0) }, 6.0);
                    text(&t_, &tf, lr, tinta);
                }
            }
        }
        _ => {
            let aviso = if a().carregando > 0 {
                tr("Carregando…")
            } else if a().falhou {
                tr("Não foi possível obter as cotações")
            } else {
                tr("Sem dados para este período")
            };
            text(&aviso, &centro, rf(g.left, g.top, x1, g.bottom), cinza);
        }
    }
    a().hits.push((Alvo::Grafico, g));

    let mut fim = g.bottom + 56.0;
    if let Some(d) = dia.as_ref() {
        let f = |v: Option<f64>| v.map(|v| numero(v, virgula())).unwrap_or_else(|| "—".into());
        let fu = a().fundamentos.get(&s).copied().unwrap_or_default();
        let gr = |v: Option<f64>| v.map(|v| grande(v, virgula())).unwrap_or_else(|| "—".into());
        let mut colunas = vec![
            vec![(tr("Abertura"), f(d.abertura)), (tr("Máxima"), f(d.maxima)), (tr("Mínima"), f(d.minima))],
            vec![(tr("Volume"), gr(d.volume))],
            vec![(tr("Máx. 52 sem."), f(d.max_ano)), (tr("Mín. 52 sem."), f(d.min_ano)), (tr("Fech. Anterior"), f(Some(d.anterior)))],
        ];
        // o Yahoo nem sempre manda estes; sem eles as linhas somem em vez de ficar só com traços
        if fu.pl.is_some() || fu.valor_mercado.is_some() {
            colunas[1].extend([(tr("P/L"), f(fu.pl)), (tr("Valor de Mercado"), gr(fu.valor_mercado))]);
        }
        if fu.lpa.is_some() {
            colunas.push(vec![(tr("Lucro por Ação"), f(fu.lpa))]);
        }
        let col = (x1 - x0) / colunas.len() as f32;
        let val_f = fmt_wa(12.0, DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_TEXT_ALIGNMENT_TRAILING);
        for (i, linhas) in colunas.iter().enumerate() {
            let x = x0 + i as f32 * col;
            if i > 0 {
                fill(rf(x, fim + 2.0, x + 0.5, fim + 58.0), fio, 0.0);
            }
            let (e, d_) = (x + if i > 0 { 10.0 } else { 0.0 }, x + col - 10.0);
            for (j, (k, v)) in linhas.iter().enumerate() {
                let y = fim + j as f32 * 20.0;
                text(k, &sub_f, rf(e, y, d_, y + 18.0), cinza);
                text(v, &val_f, rf(e, y, d_, y + 18.0), tinta);
            }
        }
        fim += 70.0;
    }
    let rodape = fmt_wa(10.0, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_TEXT_ALIGNMENT_TRAILING);
    text(&tr("Dados do Yahoo Finance, com possível atraso"), &rodape, rf(x0, fim, x1, fim + 14.0), cinza);
    fim += 24.0;
    if a().noticias.get(&s).is_some_and(|x| !x.1.is_empty()) {
        text(&tr("Notícias"), &fmt_w(15.0, DWRITE_FONT_WEIGHT_BOLD), rf(x0, fim, x1, fim + 22.0), tinta);
        fim = cartoes(&s, x0, x1, fim + 30.0, dark, tinta, cinza);
    }
    fim
}

extern "system" fn proc_(h: HWND, m: u32, w_: WPARAM, l: LPARAM) -> LRESULT {
    unsafe {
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
                mm.ptMinTrackSize = POINT { x: (760.0 * s_) as i32, y: (520.0 * s_) as i32 };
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
            WM_TIMER => {
                if w_.0 == TIMER_ATUALIZAR && !IsIconic(h).as_bool() {
                    atualizar();
                } else if w_.0 == TIMER_DIGITACAO {
                    if let Some(t) = texto_do_campo() {
                        if t != a().digitado {
                            a().digitado = t.clone();
                            buscar(t);
                        }
                    }
                }
                return LRESULT(0);
            }
            WM_COTACAO => {
                let (s, p, c) = *Box::from_raw(l.0 as *mut Chegada);
                a().carregando = a().carregando.saturating_sub(1);
                a().falhou = c.is_none();
                if let Some(c) = c {
                    a().cotacoes.insert((s, p), c);
                }
                invalidate();
                return LRESULT(0);
            }
            WM_NOTICIAS => {
                let (s, v) = *Box::from_raw(l.0 as *mut (String, Vec<Noticia>));
                // uma falha não apaga o que já havia
                if let Some(x) = a().noticias.get_mut(&s) {
                    if !v.is_empty() {
                        x.1 = v;
                    }
                }
                invalidate();
                return LRESULT(0);
            }
            WM_FUNDAMENTOS => {
                let (s, f) = *Box::from_raw(l.0 as *mut (String, Fundamentos));
                if f == Fundamentos::default() {
                    // tenta de novo na próxima vez
                    a().pedidos_f.remove(&s);
                }
                a().fundamentos.insert(s, f);
                invalidate();
                return LRESULT(0);
            }
            WM_ACHADOS => {
                let v = *Box::from_raw(l.0 as *mut Vec<(String, String, String)>);
                if w_.0 as u32 == PEDIDO_BUSCA.load(Ordering::SeqCst) && !a().digitado.is_empty() {
                    a().achados = v;
                    invalidate();
                }
                return LRESULT(0);
            }
            WM_MOUSEWHEEL => {
                let p = screen_to_client(h, l);
                let passo = wheel_delta(w_) / 120.0 * LINHA;
                if (p.x as f32 / sc()) < LADO {
                    let mx = (lista().len() as f32 * LINHA - (size().height - TOPO_LISTA)).max(0.0);
                    a().scroll = (a().scroll - passo).clamp(0.0, mx);
                } else {
                    let mx = (a().altura_dir - size().height + 10.0).max(0.0);
                    a().scroll_dir = (a().scroll_dir - passo).clamp(0.0, mx);
                }
                field_close();
                invalidate();
                return LRESULT(0);
            }
            WM_MOUSEMOVE => {
                let s_ = sc();
                let (x, y) = (get_x_lparam(l) as f32 / s_, get_y_lparam(l) as f32 / s_);
                // arrastando, o ponteiro pode sair um pouco do gráfico
                let mira = (a().arrasto.is_some() || in_rect(&a().grafico, x, y)).then_some(x);
                if mira != a().mira {
                    a().mira = mira;
                    invalidate();
                }
                let mut t = TRACKMOUSEEVENT { cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: h, dwHoverTime: 0 };
                let _ = TrackMouseEvent(&mut t);
                return LRESULT(0);
            }
            WM_LBUTTONUP | WM_CAPTURECHANGED => {
                if a().arrasto.take().is_some() {
                    if m == WM_LBUTTONUP {
                        let _ = ReleaseCapture();
                    }
                    invalidate();
                }
                return LRESULT(0);
            }
            0x02A3 /* WM_MOUSELEAVE */ => {
                if a().mira.take().is_some() {
                    invalidate();
                }
                return LRESULT(0);
            }
            WM_LBUTTONDOWN | WM_RBUTTONUP => {
                let s_ = sc();
                let (x, y) = (get_x_lparam(l) as f32 / s_, get_y_lparam(l) as f32 / s_);
                let scr = to_screen(h, get_x_lparam(l), get_y_lparam(l));
                let alvo = a().hits.iter().rev().find(|(_, r)| in_rect(r, x, y)).map(|(k, _)| *k);
                if !app2d::s().field.h.0.is_null() {
                    field_close();
                }
                match alvo {
                    Some(Alvo::Selo(_)) if m == WM_LBUTTONDOWN => {
                        a().selo = (a().selo + 1) % 3;
                        if a().selo == 2 {
                            pedir_fundamentos(lista().iter().map(|x| x.0.clone()).collect());
                        }
                        salvar();
                    }
                    Some(Alvo::Item(i) | Alvo::Selo(i)) => {
                        escolher(i);
                        if m == WM_RBUTTONUP {
                            invalidate();
                            if let Ok(mm) = CreatePopupMenu() {
                                append_menu(mm, MF_STRING, 1, &tr("Remover da Lista"));
                                if TrackPopupMenu(mm, TPM_RETURNCMD | TPM_RIGHTBUTTON, scr.x, scr.y, 0, h, None).0 == 1 {
                                    remover(i);
                                }
                                let _ = DestroyMenu(mm);
                            }
                        }
                    }
                    Some(Alvo::Achado(i)) => adicionar(i),
                    Some(Alvo::Periodo(p)) => {
                        a().periodo = p;
                        pedir_escolhida();
                    }
                    Some(Alvo::Busca) => abrir_campo(),
                    Some(Alvo::Negocios) => {
                        a().negocios = true;
                        a().scroll_dir = 0.0;
                        pedir_noticias(String::new());
                    }
                    Some(Alvo::Listas) => menu_listas(scr),
                    Some(Alvo::Noticia(i)) if m == WM_LBUTTONDOWN => {
                        let chave = if a().negocios { String::new() } else { lista().get(a().sel).map(|x| x.0.clone()).unwrap_or_default() };
                        if let Some(n) = a().noticias.get(&chave).and_then(|x| x.1.get(i)) {
                            comum::util::shell_open(&n.link, None);
                        }
                    }
                    Some(Alvo::Grafico) if m == WM_LBUTTONDOWN => {
                        a().arrasto = Some(x);
                        a().mira = Some(x);
                        SetCapture(h);
                    }
                    _ => {}
                }
                invalidate();
                return LRESULT(0);
            }
            WM_KEYDOWN => {
                let ctrl = key_down(VK_CONTROL.0);
                let k = w_.0 as u16;
                if ctrl && k == 'F' as u16 {
                    abrir_campo();
                } else if (ctrl && k == 'R' as u16) || k == VK_F5.0 {
                    a().cotacoes.clear();
                    a().noticias.clear();
                    a().pedidos_f.clear();
                    atualizar();
                    pedir_tudo();
                } else if ctrl && k == 'W' as u16 {
                    let _ = PostMessageW(h, WM_CLOSE, WPARAM(0), LPARAM(0));
                } else if k == VK_UP.0 || k == VK_DOWN.0 {
                    let n = lista().len() as i32;
                    if n > 0 {
                        escolher((a().sel as i32 + if k == VK_UP.0 { -1 } else { 1 }).clamp(0, n - 1) as usize);
                    }
                } else if k == VK_DELETE.0 {
                    remover(a().sel);
                } else if k == VK_ESCAPE.0 {
                    a().achados.clear();
                    a().digitado.clear();
                }
                invalidate();
                return LRESULT(0);
            }
            WM_DESTROY => {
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
    *A.get() = Some(App { grafico: rf(0.0, 0.0, 0.0, 0.0), ..Default::default() });
    carregar();
    set_bar_wanted(BARRA);
    set_bar_sempre(); // o app Bolsa do Mac tem a barra unificada também no Sequoia
    let Some(h) = create_main("WacOSStocksJanela", &tr("Bolsa"), proc_, 960, 640) else { std::process::exit(1) };
    show(h, SW_SHOWNORMAL);
    atualizar();
    pedir_tudo();
    unsafe {
        SetTimer(h, TIMER_ATUALIZAR, 60_000, None);
    }
    foto_aguardar(|| a().carregando > 0);
    std::process::exit(run());
}
