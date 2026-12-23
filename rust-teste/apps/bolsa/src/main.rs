//! Bolsa (o Stocks do macOS): a lista de ações e índices à esquerda, o gráfico e os números da escolhida à direita.
//! Cotações do Yahoo Finance (sem chave; podem atrasar). A lista fica em %APPDATA%\Shell\bolsa.txt.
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
use dados::{casas, com_casas, grande, numero, Cotacao};

const BARRA: f32 = 52.0;
const LADO: f32 = 290.0;
const LINHA: f32 = 56.0;
const WM_COTACAO: u32 = WM_APP + 5;
const WM_ACHADOS: u32 = WM_APP + 6;
const WM_FIELDLOST: u32 = WM_APP + 77;
const TIMER_ATUALIZAR: usize = 1;
const TIMER_DIGITACAO: usize = 2;
const AGENTE: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) WacOS-Stocks/1.0";
const HOST: &str = "query1.finance.yahoo.com";

/// (rótulo, range, interval)
const PERIODOS: [(&str, &str, &str); 7] = [("1D", "1d", "5m"), ("5D", "5d", "15m"), ("1M", "1mo", "1d"), ("6M", "6mo", "1d"), ("YTD", "ytd", "1d"), ("1A", "1y", "1d"), ("5A", "5y", "1wk")];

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
}

/// (símbolo, período, pedido da busca; None = não veio)
type Chegada = (String, usize, Option<Cotacao>);

#[derive(Default)]
struct App {
    /// (símbolo, nome)
    lista: Vec<(String, String)>,
    sel: usize,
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
    let mut v: Vec<(String, usize)> = a().lista.iter().map(|(s, _)| (s.clone(), 0)).collect();
    if a().periodo != 0 {
        if let Some((s, _)) = a().lista.get(a().sel) {
            v.insert(0, (s.clone(), a().periodo));
        }
    }
    pedir(v);
}

fn pedir_escolhida() {
    let Some((s, _)) = a().lista.get(a().sel) else { return };
    let chave = (s.clone(), a().periodo);
    if !a().cotacoes.contains_key(&chave) {
        pedir(vec![chave]);
    }
}

fn salvar() {
    if modo_foto() {
        return;
    }
    let mut v = vec!["# Bolsa do WacOS: S símbolo nome".to_string()];
    v.extend(a().lista.iter().map(|(s, n)| format!("S\t{s}\t{}", esc(n))));
    write_lines(&data_path("bolsa.txt"), &v);
}

fn carregar() -> Vec<(String, String)> {
    let linhas = read_lines(&data_path("bolsa.txt"));
    if linhas.is_empty() {
        return PADRAO.iter().map(|(s, n)| (s.to_string(), n.to_string())).collect();
    }
    linhas
        .iter()
        .filter_map(|l| {
            let f = split(l);
            (f.len() >= 3 && f[0] == "S" && dados::simbolo_ok(&f[1])).then(|| (f[1].clone(), unesc(&f[2])))
        })
        .collect()
}

fn adicionar(i: usize) {
    let Some((s, n, _)) = a().achados.get(i).cloned() else { return };
    match a().lista.iter().position(|x| x.0 == s) {
        Some(j) => a().sel = j,
        None => {
            a().lista.push((s, n));
            a().sel = a().lista.len() - 1;
            salvar();
        }
    }
    a().achados.clear();
    a().digitado.clear();
    a().scroll = (a().sel as f32 * LINHA - 200.0).max(0.0);
    let s = a().lista[a().sel].0.clone();
    let mut v = vec![(s.clone(), 0)];
    if a().periodo != 0 {
        v.push((s, a().periodo));
    }
    pedir(v);
}

fn remover(i: usize) {
    if i >= a().lista.len() {
        return;
    }
    a().lista.remove(i);
    if a().sel >= i && a().sel > 0 {
        a().sel -= 1;
    }
    salvar();
    pedir_escolhida();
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
    let preco_f = fmt_wa(13.5, DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_TEXT_ALIGNMENT_TRAILING);
    let pct_f = fmt_wa(11.0, DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_TEXT_ALIGNMENT_CENTER);
    let topo = BARRA + 40.0;
    push_clip(rf(0.0, topo, LADO, sz.height));
    if a().achados.is_empty() {
        let mut y = topo - a().scroll;
        for (i, (s, n)) in a().lista.iter().enumerate() {
            if y + LINHA > topo && y < sz.height {
                let r = rf(8.0, y, LADO - 8.0, y + LINHA - 2.0);
                let sel = i == a().sel;
                if sel {
                    fill(r, if dark { rgb(255, 255, 255, 0.12) } else { rgb(0, 0, 0, 0.08) }, 8.0);
                }
                text(s, &nome_f, rf(r.left + 8.0, y + 8.0, r.left + 118.0, y + 28.0), tinta);
                text(n, &sub_f, rf(r.left + 8.0, y + 29.0, r.left + 118.0, y + 47.0), cinza);
                match a().cotacoes.get(&(s.clone(), 0)) {
                    Some(c) => {
                        let cor = cor_de(c.variacao());
                        curva(&c.pontos, Some(c.anterior), rf(r.left + 122.0, y + 14.0, r.left + 180.0, y + 40.0), cor, 1.2, true);
                        text(&numero(c.preco, virgula()), &preco_f, rf(r.right - 86.0, y + 8.0, r.right - 8.0, y + 28.0), tinta);
                        let pr = rf(r.right - 74.0, y + 30.0, r.right - 8.0, y + 47.0);
                        fill(pr, cor, 4.0);
                        text(&format!("{}%", sinal(c.percentual(), 2)), &pct_f, pr, branco);
                    }
                    None => text("—", &preco_f, rf(r.right - 86.0, y + 8.0, r.right - 8.0, y + 28.0), cinza),
                }
                a().hits.push((Alvo::Item(i), rf(r.left, r.top.max(topo), r.right, r.bottom)));
            }
            y += LINHA;
        }
        if a().lista.is_empty() {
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
    text(&tr("Bolsa"), &fmt_w(13.0, DWRITE_FONT_WEIGHT_BOLD), rf(if bar() > 0.0 { 92.0 } else { 16.0 }, 0.0, LADO - 8.0, BARRA), tinta);

    // a escolhida
    let (x0, x1) = (LADO + 28.0, sz.width - 28.0);
    let centro = fmt_wa(14.0, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_TEXT_ALIGNMENT_CENTER);
    let area = rf(LADO, 0.0, sz.width, sz.height);
    let Some((s, n)) = a().lista.get(a().sel).cloned() else {
        end_paint();
        return;
    };
    let periodo = a().periodo;
    let c = a().cotacoes.get(&(s.clone(), periodo)).cloned();
    let dia = a().cotacoes.get(&(s.clone(), 0)).cloned();
    let mut y = BARRA - 8.0;
    text(&s, &fmt_w(24.0, DWRITE_FONT_WEIGHT_BOLD), rf(x0, y, x1, y + 34.0), tinta);
    let sw = text_w(&fmt_w(24.0, DWRITE_FONT_WEIGHT_BOLD), &s);
    let nome = dia.as_ref().or(c.as_ref()).map(|c| c.nome.clone()).unwrap_or_else(|| n.clone());
    text(&nome, &fmt(14.0), rf(x0 + sw + 12.0, y + 4.0, x1, y + 34.0), cinza);
    y += 36.0;
    if let Some(d) = dia.as_ref().or(c.as_ref()) {
        let p = numero(d.preco, virgula());
        let pf = fmt_w(28.0, DWRITE_FONT_WEIGHT_SEMI_BOLD);
        text(&p, &pf, rf(x0, y, x1, y + 36.0), tinta);
        let pw = text_w(&pf, &p);
        if let Some(c) = &c {
            // no período escolhido: contra o começo dele
            text(&format!("{} ({}%)", sinal(c.variacao(), casas(c.preco)), sinal(c.percentual(), 2)), &fmt_w(15.0, DWRITE_FONT_WEIGHT_SEMI_BOLD), rf(x0 + pw + 14.0, y + 4.0, x1, y + 36.0), cor_de(c.variacao()));
        }
        y += 34.0;
        text(&format!("{} · {}", d.bolsa, d.moeda), &sub_f, rf(x0, y, x1, y + 18.0), cinza);
        y += 26.0;
    } else {
        y += 60.0;
    }

    let larg = ((x1 - x0) / PERIODOS.len() as f32).min(58.0);
    let per_f = fmt_wa(12.0, DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_TEXT_ALIGNMENT_CENTER);
    for (i, (rotulo, ..)) in PERIODOS.iter().enumerate() {
        let r = rf(x0 + i as f32 * larg + 2.0, y, x0 + (i + 1) as f32 * larg - 2.0, y + 24.0);
        if i == periodo {
            fill(r, if dark { rgb(255, 255, 255, 0.16) } else { rgb(0, 0, 0, 0.09) }, 6.0);
        }
        text(&tr(rotulo), &per_f, r, if i == periodo { tinta } else { cinza });
        a().hits.push((Alvo::Periodo(i), r));
    }
    y += 34.0;

    let g = rf(x0, y, x1 - 62.0, (sz.height - 130.0).max(y + 80.0));
    a().grafico = g;
    match &c {
        Some(c) if c.pontos.len() >= 2 => {
            let cor = cor_de(c.variacao());
            let base = (periodo == 0).then_some(c.anterior);
            if let Some((min, max)) = curva(&c.pontos, base, g, cor, 1.8, true) {
                let eixo = fmt_wa(10.5, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_TEXT_ALIGNMENT_TRAILING);
                for k in 0..=3 {
                    let f = k as f32 / 3.0;
                    let yy = g.bottom - f * (g.bottom - g.top);
                    fill(rf(g.left, yy, g.right, yy + 0.5), fio, 0.0);
                    text(&numero(min + (max - min) * f as f64, virgula()), &eixo, rf(g.right + 4.0, yy - 8.0, x1, yy + 8.0), cinza);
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
                text(&quando(c.pontos[0].0, periodo), &p0, rf(g.left, g.bottom + 2.0, g.left + 150.0, g.bottom + 18.0), cinza);
                text(&quando(c.pontos[n].0, periodo), &eixo, rf(g.right - 150.0, g.bottom + 2.0, g.right, g.bottom + 18.0), cinza);
                if let Some(mx) = a().mira {
                    let i = (((mx - g.left) / (g.right - g.left) * n as f32).round().max(0.0) as usize).min(n);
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

    if let Some(d) = dia.as_ref() {
        let f = |v: Option<f64>| v.map(|v| numero(v, virgula())).unwrap_or_else(|| "—".into());
        let nums = [
            (tr("Abertura"), f(d.abertura)),
            (tr("Máxima"), f(d.maxima)),
            (tr("Mínima"), f(d.minima)),
            (tr("Fech. Anterior"), f(Some(d.anterior))),
            (tr("Volume"), d.volume.map(|v| grande(v, virgula())).unwrap_or_else(|| "—".into())),
            (tr("Máx. 52 sem."), f(d.max_ano)),
            (tr("Mín. 52 sem."), f(d.min_ano)),
        ];
        let col = (x1 - x0) / 4.0;
        let topo = g.bottom + 30.0;
        for (i, (k, v)) in nums.iter().enumerate() {
            let x = x0 + (i % 4) as f32 * col;
            let y = topo + (i / 4) as f32 * 38.0;
            text(k, &sub_f, rf(x, y, x + col - 8.0, y + 16.0), cinza);
            text(v, &fmt_w(13.0, DWRITE_FONT_WEIGHT_SEMI_BOLD), rf(x, y + 16.0, x + col - 8.0, y + 34.0), tinta);
        }
    }
    let rodape = fmt_wa(10.0, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_TEXT_ALIGNMENT_TRAILING);
    text(&tr("Dados do Yahoo Finance, com possível atraso"), &rodape, rf(area.left, sz.height - 18.0, x1, sz.height - 4.0), cinza);
    end_paint();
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
            WM_ACHADOS => {
                let v = *Box::from_raw(l.0 as *mut Vec<(String, String, String)>);
                if w_.0 as u32 == PEDIDO_BUSCA.load(Ordering::SeqCst) && !a().digitado.is_empty() {
                    a().achados = v;
                    invalidate();
                }
                return LRESULT(0);
            }
            WM_MOUSEWHEEL => {
                let mx = (a().lista.len() as f32 * LINHA - (size().height - BARRA - 40.0)).max(0.0);
                a().scroll = (a().scroll - wheel_delta(w_) / 120.0 * LINHA).clamp(0.0, mx);
                invalidate();
                return LRESULT(0);
            }
            WM_MOUSEMOVE => {
                let s_ = sc();
                let (x, y) = (get_x_lparam(l) as f32 / s_, get_y_lparam(l) as f32 / s_);
                let mira = in_rect(&a().grafico, x, y).then_some(x);
                if mira != a().mira {
                    a().mira = mira;
                    invalidate();
                }
                let mut t = TRACKMOUSEEVENT { cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: h, dwHoverTime: 0 };
                let _ = TrackMouseEvent(&mut t);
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
                    Some(Alvo::Item(i)) => {
                        a().sel = i;
                        pedir_escolhida();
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
                    atualizar();
                } else if ctrl && k == 'W' as u16 {
                    let _ = PostMessageW(h, WM_CLOSE, WPARAM(0), LPARAM(0));
                } else if k == VK_UP.0 || k == VK_DOWN.0 {
                    let n = a().lista.len() as i32;
                    if n > 0 {
                        a().sel = (a().sel as i32 + if k == VK_UP.0 { -1 } else { 1 }).clamp(0, n - 1) as usize;
                        pedir_escolhida();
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
    a().lista = carregar();
    set_bar_wanted(BARRA);
    let Some(h) = create_main("WacOSStocksJanela", &tr("Bolsa"), proc_, 960, 640) else { std::process::exit(1) };
    show(h, SW_SHOWNORMAL);
    atualizar();
    unsafe {
        SetTimer(h, TIMER_ATUALIZAR, 60_000, None);
    }
    foto_aguardar(|| a().carregando > 0);
    std::process::exit(run());
}
