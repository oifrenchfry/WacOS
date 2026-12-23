//! Xadrez (o Chess do macOS): contra o computador (três níveis) ou duas pessoas no mesmo PC, com desfazer, lista de
//! lances, dica, variantes (Crazyhouse, Suicida, Perdedores), tabuleiro em 3D e em quatro estilos, lances falados,
//! partidas em PGN e a partida atual guardada em %APPDATA%\Shell\xadrez.txt. As regras e o computador estão no
//! motor.rs.
//!
//!   WacOSChess [--foto saida.png]
#![windows_subsystem = "windows"]

mod motor;

use std::time::{Duration, Instant};

use comum::app2d::{self, *};
use comum::windows::Win32::Foundation::*;
use comum::windows::Win32::Graphics::Direct2D::Common::{D2D1_FIGURE_BEGIN_FILLED, D2D1_FIGURE_END_CLOSED, D2D_POINT_2F};
use comum::windows::Win32::Graphics::Direct2D::D2D1_DRAW_TEXT_OPTIONS_NONE;
use comum::windows::Win32::Graphics::DirectWrite::*;
use comum::windows::Win32::Media::Speech::{ISpVoice, SpVoice, SPF_ASYNC, SPF_PURGEBEFORESPEAK};
use comum::windows::Win32::System::Com::{CoCreateInstance, CLSCTX_ALL};
use comum::windows::Win32::UI::Input::KeyboardAndMouse::*;
use comum::windows::Win32::UI::WindowsAndMessaging::*;
use comum::*;
use motor::*;

const BARRA: f32 = 52.0;
const PAINEL: f32 = 270.0;
const WM_LANCE: u32 = WM_APP + 5;
const WM_DICA: u32 = WM_APP + 6;
/// altura de cada casa no 3D, em relação à largura da casa da frente
const DEITADO: f32 = 0.8;
/// quanto a fileira do fundo encolhe no 3D
const FUNDO: f32 = 0.35;
/// (nome, casas claras, casas escuras, moldura)
const ESTILOS: [(&str, u32, u32, u32); 4] = [
    ("Madeira", 0xECD6B0, 0xA4744E, 0x60402C),
    ("Mármore", 0xE8E8E4, 0x7A868C, 0x464A50),
    ("Metal", 0xC8CCD2, 0x6E7682, 0x3A3E46),
    ("Verde", 0xEEEED2, 0x769656, 0x3C462D),
];

#[derive(Clone, Copy)]
enum Alvo {
    Nova,
    Desfazer,
    Girar,
    Contra(usize),
    Cor(usize),
    Nivel(usize),
    Promover(i8),
    Dica,
    Menu,
    /// peça na mão (Crazyhouse)
    Mao(i8),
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
    variante: Variante,
    estilo: usize,
    tres_d: bool,
    falar: bool,
    voz: Option<ISpVoice>,
    dica: Option<Lance>,
    pensando_dica: bool,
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
            // a variante vem antes dos lances
            format!("variante\t{}", s.variante as u8),
            format!("estilo\t{}", s.estilo),
            format!("tresd\t{}", s.tres_d as u8),
            format!("falar\t{}", s.falar as u8),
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
            "variante" => {
                a().variante = [Variante::Normal, Variante::Crazyhouse, Variante::Suicida, Variante::Perdedores][v.parse().unwrap_or(0).min(3)];
                a().pos = Posicao::de_variante(a().variante);
            }
            "estilo" => a().estilo = v.parse().unwrap_or(0).min(ESTILOS.len() - 1),
            "tresd" => a().tres_d = v == "1",
            "falar" => a().falar = v == "1",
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
    s.dica = None;
}

fn nome_da_peca(p: i8) -> String {
    tr(["peão", "cavalo", "bispo", "torre", "dama", "rei"][(p.clamp(1, 6) - 1) as usize])
}
/// "e 4": separado para a voz dizer a letra
fn casa_falada(c: u8) -> String {
    format!("{} {}", (b'a' + c % 8) as char, c / 8 + 1)
}

/// diz o último lance, como o Chess do macOS
fn anunciar() {
    let s = a();
    if !s.falar || modo_foto() {
        return;
    }
    let Some(f) = s.feitos.last() else { return };
    let m = f.lance;
    let mut frase = if m.de >= MAO {
        tr("{p} entra em {b}").replace("{p}", &nome_da_peca((m.de - MAO) as i8)).replace("{b}", &casa_falada(m.para))
    } else if f.san.starts_with("O-O-O") {
        tr("roque grande")
    } else if f.san.starts_with("O-O") {
        tr("roque pequeno")
    } else {
        let p = nome_da_peca(f.antes.casas[m.de as usize].abs());
        let molde = if f.antes.captura(m) { tr("{p} {a} captura {b}") } else { tr("{p} {a} para {b}") };
        let mut x = molde.replace("{p}", &p).replace("{a}", &casa_falada(m.de)).replace("{b}", &casa_falada(m.para));
        if m.promo != 0 {
            x = format!("{x}, {}", tr("vira {p}").replace("{p}", &nome_da_peca(m.promo)));
        }
        x
    };
    if f.san.ends_with('#') {
        frase = format!("{frase}. {}", tr("Xeque-mate"));
    } else if f.san.ends_with('+') {
        frase = format!("{frase}. {}", tr("Xeque"));
    }
    if s.voz.is_none() {
        s.voz = unsafe { CoCreateInstance(&SpVoice, None, CLSCTX_ALL) }.ok();
    }
    if let Some(v) = &s.voz {
        let t = wz(&frase);
        unsafe {
            let _ = v.Speak(pc(&t), (SPF_ASYNC.0 | SPF_PURGEBEFORESPEAK.0) as u32, None);
        }
    }
}

fn empacotar(m: Lance) -> isize {
    m.de as isize | (m.para as isize) << 8 | (m.promo as isize) << 16
}
fn desempacotar(v: isize) -> Lance {
    Lance { de: v as u8, para: (v >> 8) as u8, promo: (v >> 16) as i8 }
}

/// sugere um lance para quem está na vez
fn pedir_dica() {
    if a().pensando || a().pensando_dica || vez_do_computador() || fim().is_some() {
        return;
    }
    a().pensando_dica = true;
    let (p, h) = (a().pos, historico());
    let w_ = wnd().0 as usize;
    std::thread::spawn(move || {
        if let Some(m) = pensar(&p, &h, Nivel::Medio, p.chave()) {
            unsafe {
                let _ = PostMessageW(HWND(w_ as *mut _), WM_DICA, WPARAM(p.chave() as usize), LPARAM(empacotar(m)));
            }
        }
    });
}

fn salvar_partida() {
    let Some(caminho) = pick_file(true, &[("PGN", "*.pgn")], Some("pgn"), Some(&format!("{}.pgn", tr("partida")))) else { return };
    let sans: Vec<String> = a().feitos.iter().map(|f| f.san.clone()).collect();
    if std::fs::write(&caminho, pgn(a().variante, &sans, fim())).is_err() {
        message_box(&tr("Não foi possível salvar a partida."), &tr("Xadrez"), MB_OK | MB_ICONWARNING);
    }
}

fn abrir_partida() {
    let Some(caminho) = pick_file(false, &[("PGN", "*.pgn")], None, None) else { return };
    let lido = std::fs::read(&caminho).ok().and_then(|b| ler_pgn(&String::from_utf8_lossy(&b)));
    let Some((variante, lances)) = lido else {
        message_box(&tr("Não foi possível abrir esta partida."), &tr("Xadrez"), MB_OK | MB_ICONWARNING);
        return;
    };
    cancelar();
    a().variante = variante;
    a().pos = Posicao::de_variante(variante);
    a().feitos.clear();
    for m in lances {
        aplicar(m);
    }
    // quem abriu joga o lado que está na vez
    a().humano_brancas = a().pos.brancas;
    a().virado = a().computador && !a().humano_brancas;
    salvar();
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
            unsafe {
                let _ = PostMessageW(HWND(w_ as *mut _), WM_LANCE, WPARAM(g), LPARAM(empacotar(m)));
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
    a().dica = None;
}

fn jogar(m: Lance) {
    aplicar(m);
    anunciar();
    salvar();
    talvez_pensar();
}

fn nova_partida(variante: Variante) {
    if a().feitos.len() > 1 && fim().is_none() && message_box(&tr("Começar uma nova partida? A atual será perdida."), &tr("Xadrez"), MB_OKCANCEL | MB_ICONQUESTION) != IDOK {
        return;
    }
    cancelar();
    a().variante = variante;
    a().pos = Posicao::de_variante(variante);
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
/// (x, y, escala) do ponto `u` colunas e `v` fileiras a partir do canto de cima à esquerda da tela
fn proj(u: f32, v: f32) -> (f32, f32, f32) {
    let (x0, y0, l) = a().tabuleiro;
    if !a().tres_d {
        return (x0 + u * l, y0 + v * l, 1.0);
    }
    let s0 = 1.0 / (1.0 + FUNDO);
    let s = 1.0 / (1.0 + FUNDO * (1.0 - v / 8.0));
    (x0 + 4.0 * l + (u - 4.0) * l * s, y0 + 8.0 * l * DEITADO * (s - s0) / (1.0 - s0), s)
}
/// o inverso de `proj`
fn desproj(x: f32, y: f32) -> (f32, f32) {
    let (x0, y0, l) = a().tabuleiro;
    if !a().tres_d {
        return ((x - x0) / l, (y - y0) / l);
    }
    let s0 = 1.0 / (1.0 + FUNDO);
    let s = s0 + (y - y0) / (8.0 * l * DEITADO) * (1.0 - s0);
    if s <= 0.0 {
        return (-1.0, -1.0);
    }
    (4.0 + (x - x0 - 4.0 * l) / (l * s), 8.0 * (1.0 - (1.0 / s - 1.0) / FUNDO))
}
/// coluna e fileira de `c` na tela
fn na_tela(c: u8) -> (f32, f32) {
    let (col, lin) = ((c % 8) as f32, (c / 8) as f32);
    if a().virado {
        (7.0 - col, lin)
    } else {
        (col, 7.0 - lin)
    }
}
fn casa_em(x: f32, y: f32) -> Option<u8> {
    let (u, v) = desproj(x, y);
    let (cx, cy) = (u.floor() as i32, v.floor() as i32);
    if !(0..8).contains(&cx) || !(0..8).contains(&cy) {
        return None;
    }
    let (col, lin) = if a().virado { (7 - cx, cy) } else { (cx, 7 - cy) };
    Some((lin * 8 + col) as u8)
}

/// preenche um quadrilátero
fn quad(p: [(f32, f32); 4], c: Cor) {
    let p = p.map(|(x, y)| D2D_POINT_2F { x, y });
    unsafe {
        let Ok(g) = d2d().CreatePathGeometry() else { return };
        let Ok(s) = g.Open() else { return };
        s.BeginFigure(p[0], D2D1_FIGURE_BEGIN_FILLED);
        s.AddLines(&p[1..]);
        s.EndFigure(D2D1_FIGURE_END_CLOSED);
        if s.Close().is_ok() {
            br().SetColor(&c);
            rt().FillGeometry(&g, br(), None);
        }
    }
}
/// o retângulo de casas [u0,u1]×[v0,v1], com folga em pixels nas bordas
fn area(u0: f32, v0: f32, u1: f32, v1: f32, folga: f32, c: Cor) {
    let p = |u: f32, v: f32, dx: f32, dy: f32| {
        let (x, y, _) = proj(u, v);
        (x + dx, y + dy)
    };
    quad([p(u0, v0, -folga, -folga), p(u1, v0, folga, -folga), p(u1, v1, folga, folga), p(u0, v1, -folga, folga)], c);
}
fn cor_hex(c: u32) -> Cor {
    rgb((c >> 16) as i32 & 255, (c >> 8) as i32 & 255, c as i32 & 255, 1.0)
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
        Some(Fim::Vitoria(true)) => tr("As brancas venceram"),
        Some(Fim::Vitoria(false)) => tr("As pretas venceram"),
        None => {
            let vez = if a().pos.brancas { tr("Vez das brancas") } else { tr("Vez das pretas") };
            if a().pensando {
                tr("O computador está pensando…")
            } else if a().pensando_dica {
                tr("Procurando uma dica…")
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
    let maos = a().variante == Variante::Crazyhouse;
    let tres_d = a().tres_d;
    // altura em casas: o tabuleiro, a folga das peças do fundo no 3D e as duas fileiras de peças na mão
    let (alto, acima) = if tres_d { (8.0 * DEITADO + 0.8, 0.5) } else { (8.0, 0.0) };
    let alto = alto + if maos { 1.5 } else { 0.0 };
    let lado = ((area_w - 32.0) / 8.0).min((sz.height - BARRA - 28.0) / alto).floor().max(20.0);
    let x0 = ((area_w - lado * 8.0) / 2.0).round();
    let topo = (BARRA + (sz.height - BARRA - lado * alto) / 2.0 - 4.0).round();
    let y0 = topo + lado * (acima + if maos { 0.75 } else { 0.0 });
    a().tabuleiro = (x0, y0, lado);
    let (_, claro_h, escuro_h, moldura_h) = ESTILOS[a().estilo];
    let (claro, escuro, moldura) = (cor_hex(claro_h), cor_hex(escuro_h), cor_hex(moldura_h));
    area(0.0, 0.0, 8.0, 8.0, 6.0, moldura);
    let mut base_tab = y0 + 8.0 * lado + 6.0;
    if tres_d {
        // a espessura do tabuleiro
        let (xa, ya, _) = proj(0.0, 8.0);
        let (xb, yb, _) = proj(8.0, 8.0);
        quad([(xa - 6.0, ya + 6.0), (xb + 6.0, yb + 6.0), (xb + 2.0, yb + 6.0 + lado * 0.22), (xa - 2.0, ya + 6.0 + lado * 0.22)], rgb(0, 0, 0, 0.55));
        base_tab = ya + 6.0 + lado * 0.22;
    }

    let ultimo = a().feitos.last().map(|f| f.lance);
    let destinos: Vec<u8> = match a().sel {
        Some(s) => a().pos.legais().into_iter().filter(|m| m.de == s).map(|m| m.para).collect(),
        None => Vec::new(),
    };
    let xeque = a().pos.em_xeque().then(|| a().pos.rei(if a().pos.brancas { 1 } else { -1 })).flatten();
    let coord = fmt_w((lado * 0.16).clamp(8.0, 13.0), DWRITE_FONT_WEIGHT_SEMI_BOLD);
    let simbolos = if has_font("Segoe UI Symbol") { "Segoe UI Symbol" } else { "DejaVu Sans" };
    let formato = |tam: f32| fmt_full(tam, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_TEXT_ALIGNMENT_CENTER, false, Some(simbolos));
    let pf = formato(lado * 0.74);
    for c in 0..64u8 {
        let (u, v) = na_tela(c);
        let clara = (c / 8 + c % 8) % 2 == 1;
        area(u, v, u + 1.0, v + 1.0, 0.0, if clara { claro } else { escuro });
        if ultimo.is_some_and(|m| m.de == c || m.para == c) {
            area(u, v, u + 1.0, v + 1.0, 0.0, rgb(255, 214, 10, 0.35));
        }
        if a().dica.is_some_and(|m| m.de == c || m.para == c) {
            area(u, v, u + 1.0, v + 1.0, 0.0, rgb(48, 209, 88, 0.55));
        }
        if a().sel == Some(c) {
            area(u, v, u + 1.0, v + 1.0, 0.0, rgb(10, 132, 255, 0.45));
        }
        if xeque == Some(c) {
            let (x, y, s) = proj(u + 0.5, v + 0.5);
            circle(pt(x, y), lado * s * if tres_d { 0.34 } else { 0.46 }, rgb(255, 59, 48, 0.55), true, 0.0);
        }
        // letras embaixo e números à esquerda
        let cor_c = if clara { escuro } else { claro };
        if v == 7.0 {
            let (x, y, _) = proj(u + 1.0, 8.0);
            text(&((b'a' + c % 8) as char).to_string(), &coord, rf(x - coord_w(lado), y - 16.0, x, y), cor_c);
        }
        if u == 0.0 {
            let (x, y, _) = proj(0.0, v);
            text(&(c / 8 + 1).to_string(), &coord, rf(x + 3.0, y, x + 20.0, y + 16.0), cor_c);
        }
    }
    // do fundo para a frente, para as peças de trás ficarem por baixo
    for fileira in 0..8 {
        let s = proj(0.0, fileira as f32 + 0.5).2;
        let pf3 = tres_d.then(|| formato(lado * s * 0.86));
        for c in 0..64u8 {
            let (u, v) = na_tela(c);
            if v != fileira as f32 {
                continue;
            }
            let (cx, cy, _) = proj(u + 0.5, v + 0.5);
            let p = a().pos.casas[c as usize];
            if p != 0 && !(a().arrasto.is_some() && a().sel == Some(c)) {
                match &pf3 {
                    Some(f) => {
                        let ls = lado * s * 1.1;
                        let pe = cy + lado * s * DEITADO * 0.34;
                        circle(pt(cx, pe - ls * 0.14), ls * 0.24, rgb(0, 0, 0, 0.22), true, 0.0);
                        peca(p, cx - ls / 2.0, pe - ls, ls, f);
                    }
                    None => peca(p, cx - lado / 2.0, cy - lado / 2.0, lado, &pf),
                }
            }
            if destinos.contains(&c) {
                if p != 0 {
                    circle(pt(cx, cy), lado * s * if tres_d { 0.36 } else { 0.46 }, rgb(30, 90, 40, 0.55), false, lado * 0.06);
                } else {
                    circle(pt(cx, cy), lado * s * 0.14, rgb(30, 90, 40, 0.5), true, 0.0);
                }
            }
        }
    }
    if maos {
        // em cima, a mão de quem está do outro lado
        for (brancas, y) in [(a().virado, topo), (!a().virado, base_tab + 6.0)] {
            let l = if brancas { 1 } else { -1 };
            let mao = a().pos.mao[if brancas { 0 } else { 1 }];
            let h = lado * 0.66;
            fill(rf(x0 - 6.0, y, x0 + 8.0 * lado + 6.0, y + h), if dark { rgb(52, 52, 54, 1.0) } else { rgb(218, 218, 222, 1.0) }, 8.0);
            let pm = formato(h * 0.78);
            for p in PEAO..=DAMA {
                let n = mao[p as usize];
                if n == 0 {
                    continue;
                }
                let x = x0 + (p - 1) as f32 * lado * 1.5;
                let r = rf(x, y, x + lado * 1.4, y + h);
                if a().sel == Some(MAO + p as u8) && brancas == a().pos.brancas {
                    fill(rf(x, y, x + h, y + h), rgb(10, 132, 255, 0.45), 6.0);
                }
                peca(p * l, x, y, h, &pm);
                if n > 1 {
                    text(&format!("×{n}"), &coord, rf(x + h, y + h - 18.0, x + lado * 1.4, y + h), tinta);
                }
                if brancas == a().pos.brancas {
                    a().hits.push((Alvo::Mao(p), r));
                }
            }
        }
    }
    if let (Some((mx, my)), Some(s)) = (a().arrasto, a().sel) {
        let p = if s >= MAO { (s - MAO) as i8 * if a().pos.brancas { 1 } else { -1 } } else { a().pos.casas[s as usize] };
        peca(p, mx - lado / 2.0, my - lado / 2.0, lado, &pf);
    }

    // painel
    let px = sz.width - PAINEL + 8.0;
    let pw = sz.width - 16.0;
    let rotulo = fmt_w(11.0, DWRITE_FONT_WEIGHT_SEMI_BOLD);
    let estado = fmt_full(14.0, DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_TEXT_ALIGNMENT_LEADING, true, None);
    let mut y = BARRA + 4.0;
    text(&situacao(), &estado, rf(px, y, pw, y + 42.0), tinta);
    y += 48.0;
    if a().variante != Variante::Normal {
        text(&nome_da_variante_na_tela(a().variante), &rotulo, rf(px, y - 8.0, pw, y + 10.0), cinza);
        y += 14.0;
    }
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
    let botoes = [
        ("\u{E712}", Alvo::Menu, true),
        ("\u{EA80}", Alvo::Dica, fim().is_none() && !vez_do_computador()),
        ("\u{E72C}", Alvo::Girar, true),
        ("\u{E7A7}", Alvo::Desfazer, !a().feitos.is_empty()),
        ("\u{E710}", Alvo::Nova, true),
    ];
    for (i, (ic, alvo, on)) in botoes.into_iter().enumerate() {
        let r = rf(fim_x - 32.0 - i as f32 * 40.0, 10.0, fim_x - i as f32 * 40.0, 42.0);
        glass_button(r, dark, false);
        text(ic, &icones, r, if on { tinta } else { rgb(150, 150, 150, 0.5) });
        a().hits.push((alvo, r));
        bar_button(r);
    }

    if let Some(m) = a().promovendo {
        area(0.0, 0.0, 8.0, 8.0, 0.0, rgb(0, 0, 0, 0.45));
        let (cx, cy, _) = proj(4.0, 4.0);
        let mut opcoes = vec![DAMA, TORRE, BISPO, CAVALO];
        if a().variante == Variante::Suicida {
            opcoes.push(REI);
        }
        let meio = opcoes.len() as f32 / 2.0;
        fill(rf(cx - (meio + 0.1) * lado, cy - 0.6 * lado, cx + (meio + 0.1) * lado, cy + 0.6 * lado), rgb(245, 245, 247, 1.0), 12.0);
        let l = if a().pos.casas[m.de as usize] > 0 { 1 } else { -1 };
        for (i, p) in opcoes.into_iter().enumerate() {
            let x = cx - meio * lado + i as f32 * lado;
            peca(p * l, x, cy - 0.5 * lado, lado, &pf);
            a().hits.push((Alvo::Promover(p), rf(x, cy - 0.5 * lado, x + lado, cy + 0.5 * lado)));
        }
    }
    end_paint();
}

fn nome_da_variante_na_tela(v: Variante) -> String {
    match v {
        Variante::Normal => tr("Xadrez comum"),
        Variante::Crazyhouse => "Crazyhouse".to_string(),
        Variante::Suicida => tr("Suicida"),
        Variante::Perdedores => tr("Perdedores"),
    }
}

/// o menu do botão "…"
fn menu() {
    const VARIANTES: [Variante; 4] = [Variante::Normal, Variante::Crazyhouse, Variante::Suicida, Variante::Perdedores];
    let marca = |m: bool| if m { MF_CHECKED } else { MF_STRING };
    let escolha = unsafe {
        let (Ok(m), Ok(variantes), Ok(estilos)) = (CreatePopupMenu(), CreatePopupMenu(), CreatePopupMenu()) else { return };
        for (i, v) in VARIANTES.into_iter().enumerate() {
            append_menu(variantes, marca(a().variante == v), 10 + i, &nome_da_variante_na_tela(v));
        }
        for (i, e) in ESTILOS.iter().enumerate() {
            append_menu(estilos, marca(a().estilo == i), 20 + i, &tr(e.0));
        }
        append_menu(m, MF_POPUP, variantes.0 as usize, &tr("Nova Partida"));
        append_menu(m, MF_POPUP, estilos.0 as usize, &tr("Tabuleiro"));
        append_menu(m, marca(a().tres_d), 1, &tr("Vista 3D"));
        append_menu(m, marca(a().falar), 2, &tr("Falar os Lances"));
        append_menu(m, MF_STRING, 3, &format!("{}\tCtrl+H", tr("Dica")));
        append_menu(m, MF_SEPARATOR, 0, "");
        append_menu(m, MF_STRING, 4, &format!("{}\tCtrl+S", tr("Salvar Partida…")));
        append_menu(m, MF_STRING, 5, &format!("{}\tCtrl+O", tr("Abrir Partida…")));
        let mut p = POINT::default();
        let _ = GetCursorPos(&mut p);
        let r = TrackPopupMenu(m, TPM_RETURNCMD | TPM_RIGHTBUTTON, p.x, p.y, 0, wnd(), None).0 as usize;
        // os submenus vão junto
        let _ = DestroyMenu(m);
        r
    };
    match escolha {
        1 => a().tres_d = !a().tres_d,
        2 => {
            a().falar = !a().falar;
            anunciar();
        }
        3 => pedir_dica(),
        4 => salvar_partida(),
        5 => abrir_partida(),
        10..=13 => nova_partida(VARIANTES[escolha - 10]),
        20..=23 => a().estilo = escolha - 20,
        _ => return,
    }
    salvar();
}

fn coord_w(lado: f32) -> f32 {
    (lado * 0.16).clamp(8.0, 13.0) * 0.8 + 2.0
}

fn acao(al: Alvo) {
    match al {
        Alvo::Nova => nova_partida(a().variante),
        Alvo::Dica => pedir_dica(),
        Alvo::Menu => menu(),
        // tratado no clique, que também começa o arrasto
        Alvo::Mao(_) => {}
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
                    let lance = desempacotar(l.0);
                    if a().pos.legais().contains(&lance) {
                        aplicar(lance);
                        anunciar();
                        salvar();
                    }
                    invalidate();
                }
                return LRESULT(0);
            }
            WM_DICA => {
                a().pensando_dica = false;
                // só vale se a posição ainda for a mesma
                let lance = desempacotar(l.0);
                if a().pos.chave() as usize == w_.0 && a().pos.legais().contains(&lance) {
                    a().dica = Some(lance);
                }
                invalidate();
                return LRESULT(0);
            }
            WM_LBUTTONDOWN => {
                let (x, y) = pos_dip(l);
                let alvo = a().hits.iter().rev().find(|(_, r)| in_rect(r, x, y)).map(|(k, _)| *k);
                if let Some(Alvo::Mao(p)) = alvo {
                    if !a().pensando && a().promovendo.is_none() && fim().is_none() && !vez_do_computador() {
                        a().sel = Some(MAO + p as u8);
                        a().arrasto = Some((x, y));
                        SetCapture(h);
                        invalidate();
                    }
                    return LRESULT(0);
                }
                if let Some(al) = alvo {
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
                    nova_partida(a().variante);
                } else if ctrl && k == 'H' as u16 {
                    pedir_dica();
                } else if ctrl && k == 'S' as u16 {
                    salvar_partida();
                } else if ctrl && k == 'O' as u16 {
                    abrir_partida();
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
        variante: Variante::Normal,
        estilo: 0,
        tres_d: false,
        falar: false,
        voz: None,
        dica: None,
        pensando_dica: false,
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
