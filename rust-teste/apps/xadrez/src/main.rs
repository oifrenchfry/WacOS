//! Xadrez (o Chess do macOS): contra o computador (três níveis) ou duas pessoas no mesmo PC, com desfazer, lista de
//! lances e a partida guardada em %APPDATA%\Shell\xadrez.txt. As regras e o computador estão no motor.rs.
//!
//!   WacOSChess [--foto saida.png]
#![windows_subsystem = "windows"]

mod motor;

use std::time::{Duration, Instant};

use comum::app2d::{self, *};
use comum::windows::Win32::Foundation::*;
use comum::windows::Win32::Graphics::Direct2D::D2D1_DRAW_TEXT_OPTIONS_NONE;
use comum::windows::Win32::Graphics::DirectWrite::*;
use comum::windows::Win32::UI::Input::KeyboardAndMouse::*;
use comum::windows::Win32::UI::WindowsAndMessaging::*;
use comum::*;
use motor::*;

const BARRA: f32 = 52.0;
const PAINEL: f32 = 270.0;
const WM_LANCE: u32 = WM_APP + 5;

#[derive(Clone, Copy)]
enum Alvo {
    Nova,
    Desfazer,
    Girar,
    Contra(usize),
    Cor(usize),
    Nivel(usize),
    Promover(i8),
}

struct Feito {
    antes: Posicao,
    lance: Lance,
    san: String,
}

struct App {
    pos: Posicao,
    feitos: Vec<Feito>,
    computador: bool,
    humano_brancas: bool,
    nivel: Nivel,
    virado: bool,
    sel: Option<u8>,
    /// ponteiro (DIP) enquanto arrasta a peça de `sel`
    arrasto: Option<(f32, f32)>,
    /// lance de promoção à espera da peça
    promovendo: Option<Lance>,
    /// geração do pensamento em andamento
    geracao: usize,
    pensando: bool,
    hits: Vec<(Alvo, RectF)>,
    /// canto de cima à esquerda e lado de uma casa
    tabuleiro: (f32, f32, f32),
}
static A: Global<Option<App>> = Global::new(None);
fn a() -> &'static mut App {
    A.get().as_mut().unwrap()
}

fn historico() -> Vec<u64> {
    a().feitos.iter().map(|f| f.antes.chave()).collect()
}
fn fim() -> Option<Fim> {
    a().pos.fim(&historico())
}

fn salvar() {
    if modo_foto() {
        return;
    }
    let s = a();
    let lances: Vec<String> = s.feitos.iter().map(|f| f.lance.texto()).collect();
    write_lines(
        &data_path("xadrez.txt"),
        &[
            format!("computador\t{}", s.computador as u8),
            format!("brancas\t{}", s.humano_brancas as u8),
            format!("nivel\t{}", s.nivel as u8),
            format!("virado\t{}", s.virado as u8),
            format!("lances\t{}", lances.join(" ")),
        ],
    );
}

fn carregar() {
    for l in read_lines(&data_path("xadrez.txt")) {
        let Some((k, v)) = l.split_once('\t') else { continue };
        match k {
            "computador" => a().computador = v == "1",
            "brancas" => a().humano_brancas = v == "1",
            "nivel" => a().nivel = [Nivel::Facil, Nivel::Medio, Nivel::Dificil][v.parse().unwrap_or(1).min(2)],
            "virado" => a().virado = v == "1",
            "lances" => {
                for t in v.split_whitespace() {
                    // um arquivo estragado para no primeiro lance que não vale
                    let Some(m) = a().pos.legais().into_iter().find(|m| m.texto() == t) else { break };
                    aplicar(m);
                }
            }
            _ => {}
        }
    }
}

fn aplicar(m: Lance) {
    let s = a();
    let san = s.pos.san(m);
    s.feitos.push(Feito { antes: s.pos, lance: m, san });
    s.pos = s.pos.jogar(m);
    s.sel = None;
    s.arrasto = None;
    s.promovendo = None;
}

fn vez_do_computador() -> bool {
    a().computador && a().pos.brancas != a().humano_brancas && fim().is_none()
}

fn talvez_pensar() {
    if a().pensando || !vez_do_computador() || modo_foto() {
        return;
    }
    a().pensando = true;
    a().geracao += 1;
    let (p, h, n, g) = (a().pos, historico(), a().nivel, a().geracao);
    let w_ = wnd().0 as usize;
    let semente = agora_unix() as u64 ^ (Instant::now().elapsed().as_nanos() as u64) ^ (g as u64).wrapping_mul(0x9E3779B97F4A7C15);
    std::thread::spawn(move || {
        let t0 = Instant::now();
        let m = pensar(&p, &h, n, semente);
        // responder na hora fica esquisito
        std::thread::sleep(Duration::from_millis(350).saturating_sub(t0.elapsed()));
        if let Some(m) = m {
            let v = m.de as isize | (m.para as isize) << 8 | (m.promo as isize) << 16;
            unsafe {
                let _ = PostMessageW(HWND(w_ as *mut _), WM_LANCE, WPARAM(g), LPARAM(v));
            }
        }
    });
}

/// esquece o pensamento em andamento
fn cancelar() {
    a().geracao += 1;
    a().pensando = false;
    a().sel = None;
    a().arrasto = None;
    a().promovendo = None;
}

fn jogar(m: Lance) {
    aplicar(m);
    salvar();
    talvez_pensar();
}

fn nova_partida() {
    if a().feitos.len() > 1 && fim().is_none() && message_box(&tr("Começar uma nova partida? A atual será perdida."), &tr("Xadrez"), MB_OKCANCEL | MB_ICONQUESTION) != IDOK {
        return;
    }
    cancelar();
    a().pos = Posicao::inicial();
    a().feitos.clear();
    a().virado = a().computador && !a().humano_brancas;
    salvar();
    talvez_pensar();
}

fn desfazer() {
    if a().feitos.is_empty() {
        return;
    }
    cancelar();
    // contra o computador volta até ser a vez da pessoa
    loop {
        let Some(f) = a().feitos.pop() else { break };
        a().pos = f.antes;
        if !a().computador || a().pos.brancas == a().humano_brancas {
            break;
        }
    }
    salvar();
    talvez_pensar();
}

// ---- casas e tela
fn canto(c: u8) -> (f32, f32) {
    let (x0, y0, l) = a().tabuleiro;
    let (col, lin) = ((c % 8) as f32, (c / 8) as f32);
    if a().virado {
        (x0 + (7.0 - col) * l, y0 + lin * l)
    } else {
        (x0 + col * l, y0 + (7.0 - lin) * l)
    }
}
fn casa_em(x: f32, y: f32) -> Option<u8> {
    let (x0, y0, l) = a().tabuleiro;
    let (cx, cy) = (((x - x0) / l).floor() as i32, ((y - y0) / l).floor() as i32);
    if !(0..8).contains(&cx) || !(0..8).contains(&cy) {
        return None;
    }
    let (col, lin) = if a().virado { (7 - cx, cy) } else { (cx, 7 - cy) };
    Some((lin * 8 + col) as u8)
}

fn glifo(v: i8, r: RectF, f: &IDWriteTextFormat, c: Cor) {
    let g = ['\u{265F}', '\u{265E}', '\u{265D}', '\u{265C}', '\u{265B}', '\u{265A}'][(v.unsigned_abs() - 1) as usize];
    let t = [g as u16];
    unsafe {
        br().SetColor(&c);
        rt().DrawText(&t, f, &r, br(), D2D1_DRAW_TEXT_OPTIONS_NONE, DWRITE_MEASURING_MODE_NATURAL);
    }
}
/// a peça cheia com o contorno da outra cor
fn peca(v: i8, x: f32, y: f32, l: f32, f: &IDWriteTextFormat) {
    let (dentro, fora) = if v > 0 { (rgb(250, 248, 240, 1.0), rgb(40, 30, 20, 1.0)) } else { (rgb(34, 30, 30, 1.0), rgb(225, 215, 200, 1.0)) };
    let e = (l / 60.0).max(0.8);
    for (dx, dy) in [(-e, 0.0), (e, 0.0), (0.0, -e), (0.0, e), (-e * 0.7, -e * 0.7), (e * 0.7, -e * 0.7), (-e * 0.7, e * 0.7), (e * 0.7, e * 0.7)] {
        glifo(v, rf(x + dx, y + dy, x + l + dx, y + l + dy), f, fora);
    }
    glifo(v, rf(x, y, x + l, y + l), f, dentro);
}

fn situacao() -> String {
    match fim() {
        Some(Fim::Mate(true)) => tr("Xeque-mate. As brancas venceram"),
        Some(Fim::Mate(false)) => tr("Xeque-mate. As pretas venceram"),
        Some(Fim::Afogado) => tr("Empate por afogamento"),
        Some(Fim::Cinquenta) => tr("Empate pela regra dos 50 lances"),
        Some(Fim::Repeticao) => tr("Empate por repetição"),
        Some(Fim::Material) => tr("Empate por falta de material"),
        None => {
            let vez = if a().pos.brancas { tr("Vez das brancas") } else { tr("Vez das pretas") };
            if a().pensando {
                tr("O computador está pensando…")
            } else if a().pos.em_xeque() {
                format!("{vez} · {}", tr("Xeque"))
            } else {
                vez
            }
        }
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
    clear(if dark { rgb(30, 30, 30, 1.0) } else { rgb(236, 236, 238, 1.0) });

    let area_w = sz.width - PAINEL;
    let lado = ((area_w - 32.0).min(sz.height - BARRA - 24.0) / 8.0).floor().max(20.0);
    let x0 = ((area_w - lado * 8.0) / 2.0).round();
    let y0 = (BARRA + (sz.height - BARRA - lado * 8.0) / 2.0 - 4.0).round();
    a().tabuleiro = (x0, y0, lado);
    fill(rf(x0 - 6.0, y0 - 6.0, x0 + 8.0 * lado + 6.0, y0 + 8.0 * lado + 6.0), rgb(96, 64, 44, 1.0), 6.0);

    let ultimo = a().feitos.last().map(|f| f.lance);
    let destinos: Vec<u8> = match a().sel {
        Some(s) => a().pos.legais().into_iter().filter(|m| m.de == s).map(|m| m.para).collect(),
        None => Vec::new(),
    };
    let xeque = a().pos.em_xeque().then(|| a().pos.rei(if a().pos.brancas { 1 } else { -1 })).flatten();
    let coord = fmt_w((lado * 0.16).clamp(8.0, 13.0), DWRITE_FONT_WEIGHT_SEMI_BOLD);
    let simbolos = if has_font("Segoe UI Symbol") { "Segoe UI Symbol" } else { "DejaVu Sans" };
    let pf = fmt_full(lado * 0.74, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_TEXT_ALIGNMENT_CENTER, false, Some(simbolos));
    for c in 0..64u8 {
        let (x, y) = canto(c);
        let r = rf(x, y, x + lado, y + lado);
        let clara = (c / 8 + c % 8) % 2 == 1;
        let (claro, escuro) = (rgb(236, 214, 176, 1.0), rgb(164, 116, 78, 1.0));
        fill(r, if clara { claro } else { escuro }, 0.0);
        if ultimo.is_some_and(|m| m.de == c || m.para == c) {
            fill(r, rgb(255, 214, 10, 0.35), 0.0);
        }
        if a().sel == Some(c) {
            fill(r, rgb(10, 132, 255, 0.45), 0.0);
        }
        if xeque == Some(c) {
            circle(pt(x + lado / 2.0, y + lado / 2.0), lado * 0.46, rgb(255, 59, 48, 0.55), true, 0.0);
        }
        // letras embaixo e números à esquerda
        let (col_tela, lin_tela) = (((x - x0) / lado).round() as i32, ((y - y0) / lado).round() as i32);
        let cor_c = if clara { escuro } else { claro };
        if lin_tela == 7 {
            text(&((b'a' + c % 8) as char).to_string(), &coord, rf(x + lado - coord_w(lado), y + lado - 16.0, x + lado, y + lado), cor_c);
        }
        if col_tela == 0 {
            text(&(c / 8 + 1).to_string(), &coord, rf(x + 3.0, y, x + 20.0, y + 16.0), cor_c);
        }
        let v = a().pos.casas[c as usize];
        if v != 0 && !(a().arrasto.is_some() && a().sel == Some(c)) {
            peca(v, x, y, lado, &pf);
        }
        if destinos.contains(&c) {
            if v != 0 {
                circle(pt(x + lado / 2.0, y + lado / 2.0), lado * 0.46, rgb(30, 90, 40, 0.55), false, lado * 0.06);
            } else {
                circle(pt(x + lado / 2.0, y + lado / 2.0), lado * 0.14, rgb(30, 90, 40, 0.5), true, 0.0);
            }
        }
    }
    if let (Some((mx, my)), Some(s)) = (a().arrasto, a().sel) {
        peca(a().pos.casas[s as usize], mx - lado / 2.0, my - lado / 2.0, lado, &pf);
    }

    // painel
    let px = sz.width - PAINEL + 8.0;
    let pw = sz.width - 16.0;
    let rotulo = fmt_w(11.0, DWRITE_FONT_WEIGHT_SEMI_BOLD);
    let estado = fmt_full(14.0, DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_TEXT_ALIGNMENT_LEADING, true, None);
    let mut y = BARRA + 4.0;
    text(&situacao(), &estado, rf(px, y, pw, y + 42.0), tinta);
    y += 48.0;
    let grupos: [(String, Vec<String>, usize, fn(usize) -> Alvo, bool); 3] = [
        (tr("Adversário"), vec![tr("Computador"), tr("Duas Pessoas")], if a().computador { 0 } else { 1 }, Alvo::Contra, true),
        (tr("Você joga com"), vec![tr("Brancas"), tr("Pretas")], if a().humano_brancas { 0 } else { 1 }, Alvo::Cor, a().computador),
        (tr("Nível"), vec![tr("Fácil"), tr("Médio"), tr("Difícil")], a().nivel as usize, Alvo::Nivel, a().computador),
    ];
    for (i, (nome, ops, sel, alvo, mostra)) in grupos.into_iter().enumerate() {
        if !mostra {
            continue;
        }
        text(&nome, &rotulo, rf(px, y, pw, y + 18.0), cinza);
        y += 20.0;
        let v: Vec<&str> = ops.iter().map(String::as_str).collect();
        for (k, r) in comum::kit::segmentos(i as u64 + 1, rf(px, y, pw, y + 26.0), &v, sel).into_iter().enumerate() {
            a().hits.push((alvo(k), r));
        }
        y += 36.0;
    }
    text(&tr("Lances"), &rotulo, rf(px, y, pw, y + 18.0), cinza);
    y += 20.0;
    let base = sz.height - 12.0;
    fill(rf(px, y, pw, base), if dark { rgb(44, 44, 46, 1.0) } else { rgb(255, 255, 255, 1.0) }, 8.0);
    let mono = fmt(12.5);
    let linhas = a().feitos.len().div_ceil(2);
    let cabem = (((base - y - 8.0) / 19.0).floor() as usize).max(1);
    for (n, k) in (linhas.saturating_sub(cabem)..linhas).enumerate() {
        let yy = y + 4.0 + n as f32 * 19.0;
        text(&format!("{}.", k + 1), &mono, rf(px + 10.0, yy, px + 44.0, yy + 19.0), cinza);
        text(&a().feitos[2 * k].san, &mono, rf(px + 48.0, yy, px + 130.0, yy + 19.0), tinta);
        if let Some(f) = a().feitos.get(2 * k + 1) {
            text(&f.san, &mono, rf(px + 140.0, yy, pw, yy + 19.0), tinta);
        }
    }

    // barra de cima
    let icones = fmt_full(14.0, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_TEXT_ALIGNMENT_CENTER, false, Some(&icon_family()));
    let titulo = fmt_w(13.0, DWRITE_FONT_WEIGHT_BOLD);
    let ini = if bar() > 0.0 { 92.0 } else { 16.0 };
    text(&tr("Xadrez"), &titulo, rf(ini, 0.0, ini + 160.0, BARRA), tinta);
    let fim_x = sz.width - 12.0;
    for (i, (ic, alvo, on)) in [("\u{E72C}", Alvo::Girar, true), ("\u{E7A7}", Alvo::Desfazer, !a().feitos.is_empty()), ("\u{E710}", Alvo::Nova, true)].into_iter().enumerate() {
        let r = rf(fim_x - 32.0 - i as f32 * 40.0, 10.0, fim_x - i as f32 * 40.0, 42.0);
        glass_button(r, dark, false);
        text(ic, &icones, r, if on { tinta } else { rgb(150, 150, 150, 0.5) });
        a().hits.push((alvo, r));
        bar_button(r);
    }

    if let Some(m) = a().promovendo {
        fill(rf(x0, y0, x0 + 8.0 * lado, y0 + 8.0 * lado), rgb(0, 0, 0, 0.45), 0.0);
        let cx = x0 + 4.0 * lado;
        let cy = y0 + 4.0 * lado;
        fill(rf(cx - 2.1 * lado, cy - 0.6 * lado, cx + 2.1 * lado, cy + 0.6 * lado), rgb(245, 245, 247, 1.0), 12.0);
        let l = if a().pos.casas[m.de as usize] > 0 { 1 } else { -1 };
        for (i, p) in [DAMA, TORRE, BISPO, CAVALO].into_iter().enumerate() {
            let x = cx - 2.0 * lado + i as f32 * lado;
            peca(p * l, x, cy - 0.5 * lado, lado, &pf);
            a().hits.push((Alvo::Promover(p), rf(x, cy - 0.5 * lado, x + lado, cy + 0.5 * lado)));
        }
    }
    end_paint();
}

fn coord_w(lado: f32) -> f32 {
    (lado * 0.16).clamp(8.0, 13.0) * 0.8 + 2.0
}

fn acao(al: Alvo) {
    match al {
        Alvo::Nova => nova_partida(),
        Alvo::Desfazer => desfazer(),
        Alvo::Girar => {
            a().virado = !a().virado;
            salvar();
        }
        Alvo::Contra(k) => {
            cancelar();
            a().computador = k == 0;
            salvar();
            talvez_pensar();
        }
        Alvo::Cor(k) => {
            cancelar();
            a().humano_brancas = k == 0;
            a().virado = k == 1;
            salvar();
            talvez_pensar();
        }
        Alvo::Nivel(k) => {
            cancelar();
            a().nivel = [Nivel::Facil, Nivel::Medio, Nivel::Dificil][k.min(2)];
            salvar();
            talvez_pensar();
        }
        Alvo::Promover(p) => {
            if let Some(mut m) = a().promovendo.take() {
                m.promo = p;
                jogar(m);
            }
        }
    }
}

/// tenta levar a peça selecionada para `c`; true se o lance existe
fn tentar(c: u8) -> bool {
    let Some(de) = a().sel else { return false };
    let Some(m) = a().pos.legais().into_iter().find(|m| m.de == de && m.para == c) else { return false };
    if m.promo != 0 {
        a().promovendo = Some(m);
        a().sel = None;
        a().arrasto = None;
    } else {
        jogar(m);
    }
    true
}

fn pos_dip(l: LPARAM) -> (f32, f32) {
    let s_ = sc();
    (get_x_lparam(l) as f32 / s_, get_y_lparam(l) as f32 / s_)
}

extern "system" fn proc_(h: HWND, m: u32, w_: WPARAM, l: LPARAM) -> LRESULT {
    unsafe {
        match m {
            WM_PAINT => return wm_paint(h, paint),
            WM_ERASEBKGND => return LRESULT(1),
            WM_SIZE => {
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
                mm.ptMinTrackSize = POINT { x: (680.0 * s_) as i32, y: (500.0 * s_) as i32 };
                return LRESULT(0);
            }
            WM_LANCE => {
                if w_.0 == a().geracao && a().pensando {
                    a().pensando = false;
                    let v = l.0;
                    let lance = Lance { de: v as u8, para: (v >> 8) as u8, promo: (v >> 16) as i8 };
                    if a().pos.legais().contains(&lance) {
                        aplicar(lance);
                        salvar();
                    }
                    invalidate();
                }
                return LRESULT(0);
            }
            WM_LBUTTONDOWN => {
                let (x, y) = pos_dip(l);
                if let Some(al) = a().hits.iter().rev().find(|(_, r)| in_rect(r, x, y)).map(|(k, _)| *k) {
                    acao(al);
                    invalidate();
                    return LRESULT(0);
                }
                if a().promovendo.take().is_some() {
                    invalidate();
                    return LRESULT(0);
                }
                if a().pensando || fim().is_some() || vez_do_computador() {
                    return LRESULT(0);
                }
                let Some(c) = casa_em(x, y) else { return LRESULT(0) };
                let v = a().pos.casas[c as usize];
                let minha = v != 0 && (v > 0) == a().pos.brancas;
                if minha {
                    a().sel = Some(c);
                    a().arrasto = Some((x, y));
                    SetCapture(h);
                } else if !tentar(c) {
                    a().sel = None;
                }
                invalidate();
                return LRESULT(0);
            }
            WM_MOUSEMOVE => {
                if a().arrasto.is_some() {
                    a().arrasto = Some(pos_dip(l));
                    invalidate();
                }
                return LRESULT(0);
            }
            WM_LBUTTONUP => {
                if a().arrasto.take().is_some() {
                    let _ = ReleaseCapture();
                    let (x, y) = pos_dip(l);
                    if let Some(c) = casa_em(x, y) {
                        if a().sel != Some(c) && !tentar(c) {
                            a().sel = None;
                        }
                    }
                    invalidate();
                }
                return LRESULT(0);
            }
            WM_CAPTURECHANGED => {
                if a().arrasto.take().is_some() {
                    invalidate();
                }
                return LRESULT(0);
            }
            WM_KEYDOWN => {
                let ctrl = key_down(VK_CONTROL.0);
                let k = w_.0 as u16;
                if ctrl && k == 'N' as u16 {
                    nova_partida();
                } else if ctrl && k == 'Z' as u16 {
                    desfazer();
                } else if ctrl && k == 'W' as u16 {
                    let _ = PostMessageW(h, WM_CLOSE, WPARAM(0), LPARAM(0));
                } else if k == VK_ESCAPE.0 {
                    a().sel = None;
                    a().promovendo = None;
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
    *A.get() = Some(App {
        pos: Posicao::inicial(),
        feitos: Vec::new(),
        computador: true,
        humano_brancas: true,
        nivel: Nivel::Medio,
        virado: false,
        sel: None,
        arrasto: None,
        promovendo: None,
        geracao: 0,
        pensando: false,
        hits: Vec::new(),
        tabuleiro: (0.0, 0.0, 1.0),
    });
    if !modo_foto() {
        carregar();
    }
    set_bar_wanted(BARRA);
    let Some(h) = create_main("WacOSChessJanela", &tr("Xadrez"), proc_, 920, 660) else { std::process::exit(1) };
    show(h, SW_SHOWNORMAL);
    talvez_pensar();
    std::process::exit(run());
}
