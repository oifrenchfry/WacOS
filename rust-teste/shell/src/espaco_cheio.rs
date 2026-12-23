//! Tela cheia do Mac: a janela ganha um Espaço só dela (uma Mesa do Windows criada ao lado da atual), sem a barra de
//! título e cobrindo o monitor; ao sair ela volta para a Mesa de antes, do jeito que estava, e o Espaço some. Com
//! "Esquerda/Direita da Tela" é o Split View: a janela fica numa metade, a outra mostra as janelas para escolher, e o
//! divisor do meio muda o tamanho das duas. O ponteiro no topo mostra os botões (e o título) como no Mac.
//!
//! Com mais de um monitor, ou sem as Mesas do Windows (sem o Explorador, versão sem a interface), a tela cheia é no
//! próprio lugar: trocar de Mesa levaria os outros monitores junto.
//!
//! A janela marcada com a propriedade "WacOSTelaCheia" conta como tela cheia para o Shell e a WacOSWindow.dll. O que foi
//! mudado fica em %APPDATA%\Shell\tela-cheia.txt para devolver a moldura se o Shell morrer no meio.
#![allow(dead_code)]

use std::sync::atomic::{AtomicBool, Ordering};

use comum::windows::core::*;
use comum::windows::Win32::Foundation::*;
use comum::windows::Win32::Graphics::Direct2D::*;
use comum::windows::Win32::Graphics::DirectWrite::*;
use comum::windows::Win32::Graphics::Dwm::*;
use comum::windows::Win32::Graphics::Gdi::*;
use comum::windows::Win32::System::SystemInformation::GetTickCount;
use comum::windows::Win32::UI::Input::KeyboardAndMouse::*;
use comum::windows::Win32::UI::WindowsAndMessaging::*;
use comum::*;

use crate::{apps, log, menubar, mesas, principal, shell, ui};

/// propriedade posta na janela em tela cheia (a WacOSWindow.dll lê a mesma: mj1.rs)
const PROP: PCWSTR = w!("WacOSTelaCheia");
const WM_PEDIDO: u32 = WM_APP + 1;
const T_TIQUE: usize = 1;
const TIQUE_MS: u32 = 80;
/// Mesa recém-criada: o Windows leva um instante para contar a janela nela
const CARENCIA_MS: u32 = 900;
const DIVISOR_PT: f32 = 8.0;
const TIRA_PT: f32 = 28.0;
const BOLAS_W_PT: f32 = 74.0;
const ESCOLHA_MAX: usize = 12;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Acao {
    /// entra, ou sai se já estiver
    Alternar = 0,
    Tela = 1,
    Esquerda = 2,
    Direita = 3,
}

#[derive(Clone, Copy)]
struct Antes {
    estilo: u32,
    lugar: WINDOWPLACEMENT,
}
#[derive(Clone, Copy)]
struct Janela {
    h: isize,
    pid: u32,
    antes: Antes,
    /// tinha a barra de título do Windows (nela os botões do topo vêm com o título; nas de barra própria, só os botões)
    tinha_titulo: bool,
}
struct Espaco {
    /// (a Mesa deste Espaço, a Mesa de antes); None = tela cheia no próprio lugar
    mesa: Option<(GUID, GUID)>,
    mon: RECT,
    /// da esquerda para a direita
    janelas: Vec<Janela>,
    dividido: bool,
    /// lado da primeira janela enquanto a outra metade está por escolher
    primeira_a_direita: bool,
    razao: f32,
    entrou: u32,
}
struct Candidata {
    h: isize,
    titulo: String,
    icone: HICON,
    thumb: isize,
    celula: RECT,
}
#[derive(Default)]
struct S {
    wnd: HWND,
    tira: HWND,
    tira_gpu: ui::GpuSurface,
    tira_alvo: isize,
    tira_hover: bool,
    no_topo: u32,
    divisor: HWND,
    arrastando: bool,
    escolha: HWND,
    escolha_de: isize,
    escolha_em: u32,
    escolha_focou: bool,
    escolha_hover: Option<usize>,
    cands: Vec<Candidata>,
    espacos: Vec<Espaco>,
    conferido: u32,
}
static SS: Global<Option<S>> = Global::new(None);
/// as chamadas ao Explorador (COM) deixam o laço de mensagens rodar no meio: o tique ou um clique não entram por cima
/// de uma entrada ou saída pela metade
static OCUPADO: AtomicBool = AtomicBool::new(false);
struct Trava;
impl Trava {
    fn pegar() -> Option<Trava> {
        (!OCUPADO.swap(true, Ordering::Relaxed)).then(|| Trava)
    }
}
impl Drop for Trava {
    fn drop(&mut self) {
        OCUPADO.store(false, Ordering::Relaxed);
    }
}
fn s() -> &'static mut S {
    SS.get().get_or_insert_with(S::default)
}
fn hw(h: isize) -> HWND {
    HWND(h as *mut _)
}

// ---- contas (sem janelas, para os testes)

/// o estilo da janela em tela cheia: sem barra de título, sem moldura de redimensionar e não maximizada
fn estilo_cheio(e: u32) -> u32 {
    e & !(WS_CAPTION.0 | WS_THICKFRAME.0 | WS_MAXIMIZE.0)
}
/// o estilo de volta: só a barra e a moldura voltam ao que eram; o resto é o que a janela tem agora
fn estilo_de_volta(agora: u32, antes: u32) -> u32 {
    let nossos = WS_CAPTION.0 | WS_THICKFRAME.0;
    (agora & !nossos) | (antes & nossos)
}
/// as duas metades do Split View, com o divisor de `vao` px no meio; a razão é a largura da esquerda
fn metades(mon: RECT, razao: f32, vao: i32) -> (RECT, RECT) {
    let w = mon.right - mon.left;
    let meio = mon.left + (w as f32 * razao.clamp(0.25, 0.75)).round() as i32;
    let e = RECT { right: meio - vao / 2, ..mon };
    let d = RECT { left: meio - vao / 2 + vao, ..mon };
    (e, d)
}
/// as células da escolha da outra metade, numa área de w × h
fn grade(n: usize, w: i32, h: i32) -> Vec<RECT> {
    if n == 0 || w <= 0 || h <= 0 {
        return Vec::new();
    }
    let cols = if n == 1 { 1 } else if n <= 4 { 2 } else { 3 };
    let linhas = n.div_ceil(cols);
    let m = w.min(h) / 16;
    let (cw, ch) = ((w - m * (cols as i32 + 1)) / cols as i32, ((h - m * (linhas as i32 + 1)) / linhas as i32).min(w * 2 / 5));
    let y0 = (h - (ch * linhas as i32 + m * (linhas as i32 - 1))) / 2;
    (0..n)
        .map(|k| {
            let (c, l) = ((k % cols) as i32, (k / cols) as i32);
            let na_linha = (n - (k / cols) * cols).min(cols) as i32;
            let x0 = (w - (cw * na_linha + m * (na_linha - 1))) / 2;
            let (x, y) = (x0 + c * (cw + m), y0 + l * (ch + m));
            RECT { left: x, top: y, right: x + cw, bottom: y + ch }
        })
        .collect()
}
/// cabe `src` dentro de `caixa` sem deformar, no meio
fn encaixar(src: (i32, i32), caixa: RECT) -> RECT {
    let (cw, ch) = (caixa.right - caixa.left, caixa.bottom - caixa.top);
    if src.0 <= 0 || src.1 <= 0 || cw <= 0 || ch <= 0 {
        return caixa;
    }
    let k = (cw as f32 / src.0 as f32).min(ch as f32 / src.1 as f32);
    let (w, h) = ((src.0 as f32 * k).round() as i32, (src.1 as f32 * k).round() as i32);
    let (x, y) = (caixa.left + (cw - w) / 2, caixa.top + (ch - h) / 2);
    RECT { left: x, top: y, right: x + w, bottom: y + h }
}

// ---- janelas

fn monitor_de(h: HWND) -> RECT {
    let mut mi = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
    unsafe {
        let _ = GetMonitorInfoW(MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST), &mut mi);
    }
    mi.rcMonitor
}
fn pid_de(h: HWND) -> u32 {
    let mut pid = 0;
    unsafe { GetWindowThreadProcessId(h, Some(&mut pid)) };
    pid
}
fn encoberta(h: HWND) -> bool {
    let mut c = 0u32;
    unsafe { DwmGetWindowAttribute(h, DWMWA_CLOAKED, &mut c as *mut _ as *mut _, 4).is_ok() && c != 0 }
}
/// a janela está em tela cheia (num Espaço ou no lugar)
pub fn contem(h: HWND) -> bool {
    !h.0.is_null() && !unsafe { GetPropW(h, PROP) }.0.is_null()
}
/// dá para pôr esta janela em tela cheia? (janela de app comum, que amplia e redimensiona; jogos e o que já está em
/// tela cheia por conta própria ficam de fora)
fn pode(h: HWND) -> bool {
    unsafe {
        if h.0.is_null() || !IsWindow(h).as_bool() || !IsWindowVisible(h).as_bool() || IsIconic(h).as_bool() || GetAncestor(h, GA_ROOT) != h {
            return false;
        }
        if !GetWindow(h, GW_OWNER).unwrap_or_default().0.is_null() || shell::nossa(h) || apps::is_shell_window(h) || IsHungAppWindow(h).as_bool() {
            return false;
        }
        let st = GetWindowLongW(h, GWL_STYLE) as u32;
        let ex = GetWindowLongW(h, GWL_EXSTYLE) as u32;
        if st & WS_CHILD.0 != 0 || ex & (WS_EX_TOOLWINDOW.0 | WS_EX_NOACTIVATE.0) != 0 || st & WS_MAXIMIZEBOX.0 == 0 || st & WS_THICKFRAME.0 == 0 {
            return false;
        }
        !crate::janelas::fora_de_tudo(h) && !menubar::janela_de_jogo(h) && !principal::is_fullscreen(h)
    }
}
fn guardar(h: HWND) -> Option<Janela> {
    unsafe {
        let mut lugar = WINDOWPLACEMENT { length: std::mem::size_of::<WINDOWPLACEMENT>() as u32, ..Default::default() };
        GetWindowPlacement(h, &mut lugar).ok()?;
        let estilo = GetWindowLongW(h, GWL_STYLE) as u32;
        let mut wr = RECT::default();
        GetWindowRect(h, &mut wr).ok()?;
        let mut o = POINT::default();
        let _ = ClientToScreen(h, &mut o);
        let barra = (o.y - wr.top) as f32 >= 16.0 * ui::scale(h);
        Some(Janela { h: h.0 as isize, pid: pid_de(h), antes: Antes { estilo, lugar }, tinha_titulo: barra && estilo & WS_CAPTION.0 == WS_CAPTION.0 })
    }
}
fn cantos(h: HWND, redondos: bool) {
    let v: i32 = if redondos { 0 } else { 1 }; // DWMWCP_DEFAULT / DWMWCP_DONOTROUND
    unsafe {
        let _ = DwmSetWindowAttribute(h, DWMWA_WINDOW_CORNER_PREFERENCE, &v as *const _ as *const _, 4);
    }
}
fn por(h: HWND, r: RECT) {
    unsafe {
        let _ = SetWindowPos(h, None, r.left, r.top, r.right - r.left, r.bottom - r.top, SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED);
    }
}
/// tira a moldura e põe a janela em `r`; false se o Windows recusar (janela de administrador com o Shell sem)
fn vestir(h: HWND, r: RECT) -> bool {
    unsafe {
        let _ = SetPropW(h, PROP, HANDLE(1 as *mut _));
        if IsZoomed(h).as_bool() {
            let _ = ShowWindow(h, SW_RESTORE);
        }
        let st = GetWindowLongW(h, GWL_STYLE) as u32;
        SetWindowLongW(h, GWL_STYLE, estilo_cheio(st) as i32);
        if GetWindowLongW(h, GWL_STYLE) as u32 & WS_CAPTION.0 == WS_CAPTION.0 {
            let _ = RemovePropW(h, PROP);
            return false;
        }
        cantos(h, false);
        por(h, r);
    }
    true
}
/// ainda é a mesma janela? (o identificador de uma fechada pode ir para outra)
fn mesma(j: &Janela) -> bool {
    unsafe { IsWindow(hw(j.h)).as_bool() && pid_de(hw(j.h)) == j.pid }
}
/// devolve a moldura, o tamanho e o estado (maximizada) de antes
fn despir(h: HWND, antes: &Antes) {
    unsafe {
        if !IsWindow(h).as_bool() {
            return;
        }
        let _ = RemovePropW(h, PROP);
        let st = GetWindowLongW(h, GWL_STYLE) as u32;
        SetWindowLongW(h, GWL_STYLE, estilo_de_volta(st, antes.estilo) as i32);
        cantos(h, true);
        let _ = SetWindowPos(h, None, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED);
        let mut lugar = antes.lugar;
        if IsIconic(h).as_bool() {
            lugar.showCmd = SW_SHOWMINNOACTIVE.0 as u32;
        } else if !IsWindowVisible(h).as_bool() {
            lugar.showCmd = SW_HIDE.0 as u32;
        }
        let _ = SetWindowPlacement(h, &lugar);
    }
}
fn retangulos(e: &Espaco) -> Vec<RECT> {
    if !e.dividido {
        return vec![e.mon; e.janelas.len()];
    }
    let vao = (DIVISOR_PT * ui::scale(hw(e.janelas.first().map(|j| j.h).unwrap_or(0)))).round() as i32;
    let (a, b) = metades(e.mon, e.razao, vao);
    if e.janelas.len() == 1 {
        vec![if e.primeira_a_direita { b } else { a }]
    } else {
        vec![a, b]
    }
}
fn arrumar(e: &Espaco) {
    for (j, r) in e.janelas.iter().zip(retangulos(e)) {
        por(hw(j.h), r);
    }
}

// ---- pedidos

/// chamado de qualquer lugar do Shell (menu verde, barra de menus, teclado): feito na próxima volta do laço
pub fn pedir(h: HWND, a: Acao) {
    let w = s().wnd;
    if !w.0.is_null() && !h.0.is_null() {
        unsafe {
            let _ = PostMessageW(w, WM_PEDIDO, WPARAM(h.0 as usize), LPARAM(a as isize));
        }
    }
}
/// o clique no botão verde (da WacOSWindow.dll ou de um app nosso): true se o Shell fica com ele
pub fn pedido_do_verde(h: HWND) -> bool {
    if s().wnd.0.is_null() {
        return false;
    }
    if contem(h) {
        pedir(h, Acao::Alternar);
        return true;
    }
    if shell::setting("verde_tela_cheia", "1") != "1" || !pode(h) {
        return false;
    }
    pedir(h, Acao::Tela);
    true
}
/// vai dar certo entrar? (o menu verde volta ao comportamento antigo quando não)
pub fn aceita(h: HWND) -> bool {
    !s().wnd.0.is_null() && !contem(h) && pode(h)
}
/// para o check_fullscreen: o diálogo de uma janela em tela cheia, ou um dos nossos botões por cima dela, contam como ela
pub fn frente(fg: HWND) -> HWND {
    let st = s();
    if st.espacos.is_empty() || fg.0.is_null() {
        return fg;
    }
    if fg == st.tira || fg == st.divisor || fg == st.escolha {
        return st.espacos.iter().flat_map(|e| e.janelas.iter()).map(|j| hw(j.h)).find(|h| !encoberta(*h)).unwrap_or(fg);
    }
    let mut x = fg;
    for _ in 0..4 {
        if contem(x) {
            return x;
        }
        x = unsafe { GetWindow(x, GW_OWNER) }.unwrap_or_default();
        if x.0.is_null() {
            break;
        }
    }
    fg
}

fn onde(h: isize) -> Option<usize> {
    s().espacos.iter().position(|e| e.janelas.iter().any(|j| j.h == h))
}
fn entrar(h: HWND, a: Acao) {
    if contem(h) || !pode(h) {
        return;
    }
    fechar_escolha(true);
    let Some(j) = guardar(h) else { return };
    let mon = monitor_de(h);
    let dividir = matches!(a, Acao::Esquerda | Acao::Direita);
    // as outras janelas para a outra metade, antes de trocar de Mesa (lá elas ficam encobertas)
    let cands = if dividir { candidatas(h, mon) } else { Vec::new() };
    let dividir = dividir && !cands.is_empty();
    let mesa = if unsafe { GetSystemMetrics(SM_CMONITORS) } > 1 { None } else { mesas::criar_espaco(h) };
    let e = Espaco { mesa, mon, janelas: vec![j], dividido: dividir, primeira_a_direita: a == Acao::Direita, razao: 0.5, entrou: unsafe { GetTickCount() } };
    if !vestir(h, retangulos(&e)[0]) {
        log!("tela cheia: o Windows não deixou mudar a janela (de administrador?)");
        if let Some((nova, origem)) = mesa {
            mesas::levar(h, origem);
            mesas::ir(origem);
            mesas::apagar(nova, origem);
        }
        return;
    }
    let metade_livre = if dividir {
        let vao = (DIVISOR_PT * ui::scale(h)).round() as i32;
        let (e_, d_) = metades(mon, 0.5, vao);
        Some(if a == Acao::Direita { e_ } else { d_ })
    } else {
        None
    };
    s().espacos.push(e);
    gravar();
    shell::traz_pra_frente(h);
    log!("tela cheia: '{}' {}", shell::window_text(h), if mesa.is_some() { "num Espaço novo" } else { "no lugar" });
    unsafe {
        SetTimer(s().wnd, T_TIQUE, TIQUE_MS, None);
    }
    if let Some(r) = metade_livre {
        abrir_escolha(h, r, cands);
    }
    principal::check_fullscreen();
}
/// a janela deixa a tela cheia e volta para a Mesa de antes; sem janelas, o Espaço some
fn sair(h: isize) {
    let Some(i) = onde(h) else { return };
    fechar_escolha(false);
    esconder_camadas();
    let e = &mut s().espacos[i];
    let k = e.janelas.iter().position(|j| j.h == h).unwrap_or(0);
    let j = e.janelas.remove(k);
    let mesa = e.mesa;
    let vazio = e.janelas.is_empty();
    let w = hw(j.h);
    let viva = mesma(&j);
    if let Some((nova, origem)) = mesa {
        if viva {
            mesas::levar(w, origem);
        }
        if mesas::atual() == Some(nova) {
            mesas::ir(origem);
        }
    }
    if viva {
        despir(w, &j.antes);
    }
    if vazio {
        if let Some((nova, origem)) = mesa {
            mesas::apagar(nova, origem);
        }
        s().espacos.remove(i);
    } else {
        // Split View: a que fica ocupa a tela toda, como no Mac
        let e = &mut s().espacos[i];
        e.dividido = false;
        arrumar(e);
    }
    gravar();
    if viva && unsafe { IsWindowVisible(w).as_bool() && !IsIconic(w).as_bool() } {
        shell::traz_pra_frente(w);
    }
    log!("tela cheia: saiu ({} janela(s) continuam)", s().espacos.iter().map(|e| e.janelas.len()).sum::<usize>());
    principal::check_fullscreen();
}
/// a janela deixou o Espaço por fora (Mission Control, a própria janela): devolve a moldura sem trocar de Mesa
fn largar(i: usize, k: usize) {
    let j = s().espacos[i].janelas.remove(k);
    despir(hw(j.h), &j.antes);
}
/// tira os Espaços que ficaram sem janelas
fn limpar() {
    let mut i = 0;
    while i < s().espacos.len() {
        if !s().espacos[i].janelas.is_empty() {
            i += 1;
            continue;
        }
        let e = s().espacos.remove(i);
        if let Some((nova, origem)) = e.mesa {
            if mesas::atual() == Some(nova) {
                mesas::ir(origem);
            }
            mesas::apagar(nova, origem);
        }
    }
}

// ---- o tique: fechadas, minimizadas, levadas para outra Mesa, Mesa apagada, resolução nova, botões do topo

fn tique() {
    let agora = unsafe { GetTickCount() };
    let devagar = agora.wrapping_sub(s().conferido) >= 500;
    if devagar {
        s().conferido = agora;
    }
    let mut mudou = false;
    let mut i = 0;
    while i < s().espacos.len() {
        let assentado = agora.wrapping_sub(s().espacos[i].entrou) >= CARENCIA_MS;
        let mesa = s().espacos[i].mesa;
        if devagar && assentado && mesa.is_some_and(|(nova, _)| !mesas::existe(nova)) {
            // o usuário apagou o Espaço no Mission Control: o Windows já mudou as janelas de Mesa
            while !s().espacos[i].janelas.is_empty() {
                largar(i, 0);
            }
            s().espacos.remove(i);
            mudou = true;
            continue;
        }
        let mut k = 0;
        while k < s().espacos[i].janelas.len() {
            let j = s().espacos[i].janelas[k];
            let h = hw(j.h);
            let (viva, minimizada) = unsafe { (IsWindow(h).as_bool() && IsWindowVisible(h).as_bool() && pid_de(h) == j.pid, IsIconic(h).as_bool()) };
            let estilo = unsafe { GetWindowLongW(h, GWL_STYLE) as u32 };
            // fechada, na bandeja, minimizada ou com a barra de volta (o app restaurou): sai da tela cheia
            if !viva || minimizada || (assentado && estilo & WS_CAPTION.0 == WS_CAPTION.0) {
                sair(j.h);
                return; // a lista mudou: o resto no próximo tique
            }
            if devagar && assentado && mesa.is_some_and(|(nova, _)| mesas::mesa_da_janela(h).is_some_and(|m| m != nova)) {
                largar(i, k);
                s().espacos[i].dividido = false;
                arrumar(&s().espacos[i]);
                mudou = true;
                continue;
            }
            // arrastada pela barra própria, maximizada ou encaixada: volta para o lugar dela
            if devagar && assentado && !encoberta(h) && unsafe { GetAsyncKeyState(VK_LBUTTON.0 as i32) } >= 0 {
                let alvo = retangulos(&s().espacos[i])[k];
                let mut r = RECT::default();
                unsafe {
                    let ampliada = IsZoomed(h).as_bool();
                    if GetWindowRect(h, &mut r).is_ok() && (ampliada || (r.left, r.top) != (alvo.left, alvo.top)) {
                        if ampliada {
                            let _ = ShowWindow(h, SW_RESTORE);
                        }
                        por(h, alvo);
                    }
                }
            }
            k += 1;
        }
        if devagar && assentado {
            if let Some(h) = s().espacos[i].janelas.first().map(|j| hw(j.h)) {
                let mon = monitor_de(h);
                if !encoberta(h) && mon != s().espacos[i].mon {
                    s().espacos[i].mon = mon;
                    arrumar(&s().espacos[i]);
                }
            }
        }
        i += 1;
    }
    if mudou {
        limpar();
        gravar();
        principal::check_fullscreen();
    }
    if s().espacos.is_empty() {
        fechar_escolha(false);
        esconder_camadas();
        unsafe {
            let _ = KillTimer(s().wnd, T_TIQUE);
        }
        return;
    }
    vigiar_escolha();
    camadas();
}

// ---- os botões do topo e o divisor

fn esconder(h: HWND) {
    if !h.0.is_null() {
        unsafe {
            if IsWindowVisible(h).as_bool() {
                let _ = ShowWindow(h, SW_HIDE);
            }
        }
    }
}
fn esconder_camadas() {
    esconder(s().tira);
    esconder(s().divisor);
    s().tira_alvo = 0;
    s().no_topo = 0;
}
/// o Espaço na tela e na frente (a janela dele, ou o Shell, com o foco)
fn na_tela() -> Option<usize> {
    let fg = frente(unsafe { GetForegroundWindow() });
    let nosso = shell::nossa(fg);
    s().espacos.iter().position(|e| e.janelas.iter().any(|j| !encoberta(hw(j.h)) && (hw(j.h) == fg || (nosso && e.mesa.is_some()))))
}
fn camadas() {
    let Some(i) = na_tela() else {
        esconder_camadas();
        return;
    };
    let st = s();
    let e = &st.espacos[i];
    let sc = ui::scale(hw(e.janelas[0].h));
    // divisor
    if e.dividido && e.janelas.len() == 2 {
        let vao = (DIVISOR_PT * sc).round() as i32;
        let (a, _) = metades(e.mon, e.razao, vao);
        let alvo = RECT { left: a.right, top: e.mon.top, right: a.right + vao, bottom: e.mon.bottom };
        let mut r = RECT::default();
        unsafe {
            let _ = GetWindowRect(st.divisor, &mut r);
            if r != alvo || !IsWindowVisible(st.divisor).as_bool() {
                let _ = SetWindowPos(st.divisor, HWND_TOPMOST, alvo.left, alvo.top, vao, alvo.bottom - alvo.top, SWP_NOACTIVATE | SWP_SHOWWINDOW);
                let _ = InvalidateRect(st.divisor, None, true);
            }
        }
    } else {
        esconder(st.divisor);
    }
    // botões do topo
    let mut p = POINT::default();
    if unsafe { GetCursorPos(&mut p) }.is_err() {
        return;
    }
    let mon = e.mon;
    let barra = if shell::setting("barra_tela_cheia", "1") == "1" { menubar::height() } else { 0 };
    let dentro_x = p.x >= mon.left && p.x < mon.right;
    let agora = unsafe { GetTickCount() };
    let visivel = unsafe { IsWindowVisible(st.tira).as_bool() };
    if visivel {
        let mut r = RECT::default();
        unsafe {
            let _ = GetWindowRect(st.tira, &mut r);
        }
        if !dentro_x || p.y > r.bottom + (8.0 * sc) as i32 {
            esconder(st.tira);
            st.tira_alvo = 0;
            st.no_topo = 0;
        }
        return;
    }
    if !(dentro_x && p.y >= mon.top && p.y <= mon.top + 1) || unsafe { GetAsyncKeyState(VK_LBUTTON.0 as i32) } < 0 {
        st.no_topo = 0;
        return;
    }
    if st.no_topo == 0 {
        st.no_topo = agora | 1;
        return;
    }
    if agora.wrapping_sub(st.no_topo) < 120 {
        return;
    }
    let rs = retangulos(e);
    let k = rs.iter().position(|r| p.x >= r.left && p.x < r.right).unwrap_or(0).min(e.janelas.len() - 1);
    let (j, r) = (e.janelas[k], rs[k]);
    let w = if j.tinha_titulo { r.right - r.left } else { (BOLAS_W_PT * sc).round() as i32 };
    // encostados à direita quando o usuário usa os botões à direita
    let x = if !j.tinha_titulo && comum::semaforo::direita() { r.right - w } else { r.left };
    st.tira_alvo = j.h;
    st.tira_hover = false;
    unsafe {
        let _ = SetWindowPos(st.tira, HWND_TOPMOST, x, mon.top + barra, w, (TIRA_PT * sc).round() as i32, SWP_NOACTIVATE | SWP_SHOWWINDOW);
    }
    pintar_tira();
}
/// o ponteiro nos botões do topo (ou a caminho deles): a barra de menus revelada não some
pub fn sobre_a_tira(p: POINT) -> bool {
    let t = s().tira;
    let mut r = RECT::default();
    unsafe { !t.0.is_null() && IsWindowVisible(t).as_bool() && GetWindowRect(t, &mut r).is_ok() && p.x >= r.left && p.x < r.right && p.y <= r.bottom + 8 }
}
fn luz(k: i32, largura: f32) -> f32 {
    comum::semaforo::luz_x(k, largura, 17.0, 20.0)
}
fn pintar_tira() {
    let st = s();
    if st.tira.0.is_null() || st.tira_alvo == 0 {
        return;
    }
    let mut cr = RECT::default();
    unsafe {
        let _ = GetClientRect(st.tira, &mut cr);
    }
    let sc = ui::scale(st.tira);
    let Some(dc) = ui::gpu_begin(&mut st.tira_gpu, cr.right, cr.bottom, sc) else { return };
    let dark = ui::dark();
    let (w, h) = (cr.right as f32 / sc, cr.bottom as f32 / sc);
    let rt: ID2D1RenderTarget = dc.cast().unwrap();
    unsafe {
        let Ok(br) = rt.CreateSolidColorBrush(&col(0.0, 0.0, 0.0, 1.0), None) else {
            ui::gpu_end(&mut st.tira_gpu);
            return;
        };
        br.SetColor(&if dark { col(0.16, 0.16, 0.17, 0.98) } else { col(0.93, 0.93, 0.94, 0.98) });
        rt.FillRectangle(&rf(0.0, 0.0, w, h), &br);
        let titulo = st.espacos.iter().flat_map(|e| e.janelas.iter()).find(|j| j.h == st.tira_alvo).is_some_and(|j| j.tinha_titulo);
        if titulo {
            let f = ui::format(13.0, DWRITE_FONT_WEIGHT_SEMI_BOLD, false, DWRITE_TEXT_ALIGNMENT_CENTER);
            let _ = f.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
            let _ = comum::cjk::quebrar(&f, DWRITE_WORD_WRAPPING_NO_WRAP);
            let v = if dark { 1.0 } else { 0.0 };
            br.SetColor(&col(v, v, v, 0.85));
            let t: Vec<u16> = shell::window_text(hw(st.tira_alvo)).encode_utf16().collect();
            rt.DrawText(&t, &f, &rf(78.0, 0.0, w - 78.0, h), &br, D2D1_DRAW_TEXT_OPTIONS_CLIP, DWRITE_MEASURING_MODE_NATURAL);
        }
        // vermelho fecha; o amarelo fica apagado (em tela cheia o Mac não minimiza); verde sai
        let amarelo = if dark { col(1.0, 1.0, 1.0, 0.18) } else { col(0.0, 0.0, 0.0, 0.14) };
        let cores = [col(1.0, 0.373, 0.345, 1.0), amarelo, col(0.157, 0.784, 0.251, 1.0)];
        for (k, cor) in cores.iter().enumerate() {
            let (x, y) = (luz(k as i32, w), h / 2.0);
            br.SetColor(cor);
            rt.FillEllipse(&ell(pt(x, y), 6.0, 6.0), &br);
            if !st.tira_hover || k == 1 {
                continue;
            }
            br.SetColor(&col(0.0, 0.0, 0.0, 0.55));
            if k == 0 {
                rt.DrawLine(pt(x - 2.5, y - 2.5), pt(x + 2.5, y + 2.5), &br, 1.2, None);
                rt.DrawLine(pt(x - 2.5, y + 2.5), pt(x + 2.5, y - 2.5), &br, 1.2, None);
            } else {
                // setas para dentro: sair da tela cheia
                rt.DrawLine(pt(x - 3.5, y + 0.8), pt(x - 0.8, y + 0.8), &br, 1.3, None);
                rt.DrawLine(pt(x - 0.8, y + 0.8), pt(x - 0.8, y + 3.5), &br, 1.3, None);
                rt.DrawLine(pt(x + 3.5, y - 0.8), pt(x + 0.8, y - 0.8), &br, 1.3, None);
                rt.DrawLine(pt(x + 0.8, y - 0.8), pt(x + 0.8, y - 3.5), &br, 1.3, None);
            }
        }
    }
    ui::gpu_end(&mut st.tira_gpu);
}
/// qual botão está em x (px do cliente da tira): 0 fechar, 2 sair; -1 nenhum
fn botao_em(x: i32) -> i32 {
    let st = s();
    let mut cr = RECT::default();
    unsafe {
        let _ = GetClientRect(st.tira, &mut cr);
    }
    let sc = ui::scale(st.tira);
    let w = cr.right as f32 / sc;
    [0, 2].into_iter().find(|&k| (x as f32 / sc - luz(k, w)).abs() <= 9.0).unwrap_or(-1)
}
unsafe extern "system" fn tira_proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match m {
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            BeginPaint(h, &mut ps);
            let _ = EndPaint(h, &ps);
            pintar_tira();
            return LRESULT(0);
        }
        WM_MOUSEACTIVATE => return LRESULT(MA_NOACTIVATE as isize),
        WM_MOUSEMOVE => {
            let sobre = botao_em(get_x_lparam(l)) >= 0;
            if sobre != s().tira_hover {
                s().tira_hover = sobre;
                pintar_tira();
            }
            return LRESULT(0);
        }
        WM_LBUTTONUP => {
            let Some(_t) = Trava::pegar() else { return LRESULT(0) };
            let alvo = s().tira_alvo;
            match botao_em(get_x_lparam(l)) {
                0 => {
                    let _ = PostMessageW(hw(alvo), WM_SYSCOMMAND, WPARAM(SC_CLOSE as usize), LPARAM(0));
                    esconder_camadas();
                }
                2 => sair(alvo),
                _ => {}
            }
            return LRESULT(0);
        }
        _ => {}
    }
    DefWindowProcW(h, m, w, l)
}
unsafe extern "system" fn divisor_proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match m {
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            let dc = BeginPaint(h, &mut ps);
            let mut cr = RECT::default();
            let _ = GetClientRect(h, &mut cr);
            let preto = CreateSolidBrush(COLORREF(0));
            let cinza = CreateSolidBrush(COLORREF(0x0080_8080));
            FillRect(dc, &cr, preto);
            // a alça no meio
            let (cx, cy, meia) = (cr.right / 2, cr.bottom / 2, cr.right * 3);
            FillRect(dc, &RECT { left: cx - 2, top: cy - meia, right: cx + 2, bottom: cy + meia }, cinza);
            let _ = DeleteObject(preto);
            let _ = DeleteObject(cinza);
            let _ = EndPaint(h, &ps);
            return LRESULT(0);
        }
        WM_MOUSEACTIVATE => return LRESULT(MA_NOACTIVATE as isize),
        WM_LBUTTONDOWN => {
            s().arrastando = true;
            SetCapture(h);
            return LRESULT(0);
        }
        WM_MOUSEMOVE if s().arrastando => {
            let Some(_t) = Trava::pegar() else { return LRESULT(0) };
            let mut p = POINT::default();
            if GetCursorPos(&mut p).is_ok() {
                if let Some(i) = na_tela() {
                    let e = &mut s().espacos[i];
                    let razao = ((p.x - e.mon.left) as f32 / (e.mon.right - e.mon.left).max(1) as f32).clamp(0.25, 0.75);
                    if (razao - e.razao).abs() > 0.004 {
                        e.razao = razao;
                        arrumar(e);
                        camadas();
                    }
                }
            }
            return LRESULT(0);
        }
        WM_LBUTTONUP => {
            s().arrastando = false;
            let _ = ReleaseCapture();
            return LRESULT(0);
        }
        WM_CAPTURECHANGED => s().arrastando = false,
        _ => {}
    }
    DefWindowProcW(h, m, w, l)
}

// ---- Split View: a escolha da outra metade

fn icone_de(h: HWND) -> HICON {
    unsafe {
        let mut r = 0usize;
        SendMessageTimeoutW(h, WM_GETICON, WPARAM(ICON_BIG as usize), LPARAM(0), SMTO_ABORTIFHUNG, 60, Some(&mut r));
        if r == 0 {
            r = GetClassLongPtrW(h, GCLP_HICON) as usize;
        }
        HICON(r as *mut _)
    }
}
/// as janelas da Mesa e do monitor de `alvo` que podem ir para a outra metade, da frente para trás
fn candidatas(alvo: HWND, mon: RECT) -> Vec<Candidata> {
    let mut v = Vec::new();
    unsafe {
        let mut h = GetTopWindow(None).unwrap_or_default();
        while !h.0.is_null() && v.len() < ESCOLHA_MAX {
            let titulo = shell::window_text(h);
            if h != alvo && !titulo.is_empty() && !encoberta(h) && !contem(h) && !crate::palco::estacionada(h) && monitor_de(h) == mon && pode(h) {
                v.push(Candidata { h: h.0 as isize, titulo, icone: icone_de(h), thumb: 0, celula: RECT::default() });
            }
            h = GetWindow(h, GW_HWNDNEXT).unwrap_or_default();
        }
    }
    v
}
fn abrir_escolha(primeira: HWND, r: RECT, cands: Vec<Candidata>) {
    let st = s();
    st.cands = cands;
    st.escolha_de = primeira.0 as isize;
    st.escolha_em = unsafe { GetTickCount() };
    st.escolha_hover = None;
    st.escolha_focou = false;
    let (w, h) = (r.right - r.left, r.bottom - r.top);
    unsafe {
        let _ = SetWindowPos(st.escolha, HWND_TOPMOST, r.left, r.top, w, h, SWP_SHOWWINDOW);
        let sc = ui::scale(st.escolha);
        let rotulo = (26.0 * sc) as i32;
        let celulas = grade(st.cands.len(), w, h);
        for (c, celula) in st.cands.iter_mut().zip(celulas) {
            c.celula = celula;
            let area = RECT { bottom: celula.bottom - rotulo, ..celula };
            let Ok(t) = DwmRegisterThumbnail(st.escolha, hw(c.h)) else { continue };
            c.thumb = t;
            let dst = DwmQueryThumbnailSourceSize(t).map(|z| encaixar((z.cx, z.cy), area)).unwrap_or(area);
            let props = DWM_THUMBNAIL_PROPERTIES { dwFlags: DWM_TNP_RECTDESTINATION | DWM_TNP_VISIBLE, rcDestination: dst, fVisible: BOOL(1), ..Default::default() };
            let _ = DwmUpdateThumbnailProperties(t, &props);
        }
        let _ = InvalidateRect(st.escolha, None, true);
    }
    shell::traz_pra_frente(st.escolha);
}
fn soltar_cands() -> bool {
    let st = s();
    let aberta = !st.escolha.0.is_null() && unsafe { IsWindowVisible(st.escolha).as_bool() };
    for c in st.cands.drain(..) {
        if c.thumb != 0 {
            unsafe {
                let _ = DwmUnregisterThumbnail(c.thumb);
            }
        }
    }
    esconder(st.escolha);
    aberta
}
/// fecha a escolha; com `cheia`, a primeira janela (sem par) ocupa a tela toda
fn fechar_escolha(cheia: bool) {
    let primeira = s().escolha_de;
    if !soltar_cands() {
        return;
    }
    if !cheia {
        return;
    }
    if let Some(i) = onde(primeira) {
        let e = &mut s().espacos[i];
        if e.janelas.len() < 2 {
            e.dividido = false;
            arrumar(e);
        }
    }
}
/// clicar fora da escolha (na primeira janela, em outro app) ou trocar de Mesa: fica só a primeira, em tela cheia
fn vigiar_escolha() {
    let st = s();
    if st.escolha.0.is_null() || unsafe { !IsWindowVisible(st.escolha).as_bool() } {
        return;
    }
    let primeira = hw(st.escolha_de);
    let assentado = unsafe { GetTickCount() }.wrapping_sub(st.escolha_em) >= CARENCIA_MS;
    let fg = unsafe { GetForegroundWindow() };
    st.escolha_focou |= fg == st.escolha;
    let saiu = st.escolha_focou && !fg.0.is_null() && fg != st.escolha && !shell::nossa(fg);
    if assentado && (encoberta(primeira) || fg == primeira || saiu) {
        fechar_escolha(true);
    }
}
fn juntar(k: usize) {
    let st = s();
    let Some(c) = st.cands.get(k) else { return };
    let (h, primeira) = (hw(c.h), st.escolha_de);
    let Some(i) = onde(primeira) else {
        fechar_escolha(false);
        return;
    };
    let mesa = s().espacos[i].mesa;
    // ela está na outra Mesa: leva primeiro, depois tira a moldura
    if unsafe { !IsWindow(h).as_bool() || IsIconic(h).as_bool() } || mesa.is_some_and(|(nova, _)| !mesas::levar(h, nova)) {
        fechar_escolha(true);
        return;
    }
    let Some(j) = guardar(h) else {
        fechar_escolha(true);
        return;
    };
    soltar_cands();
    let e = &mut s().espacos[i];
    let na_esquerda = e.primeira_a_direita;
    if na_esquerda {
        e.janelas.insert(0, j);
    } else {
        e.janelas.push(j);
    }
    let r = retangulos(e)[if na_esquerda { 0 } else { 1 }];
    if !vestir(h, r) {
        e.janelas.retain(|x| x.h != j.h);
        e.dividido = false;
        arrumar(e);
        if let Some((_, origem)) = mesa {
            mesas::levar(h, origem);
        }
    }
    gravar();
    shell::traz_pra_frente(h);
    principal::check_fullscreen();
}
fn pintar_escolha(h: HWND) {
    let st = s();
    unsafe {
        let mut ps = PAINTSTRUCT::default();
        let dc = BeginPaint(h, &mut ps);
        let mut cr = RECT::default();
        let _ = GetClientRect(h, &mut cr);
        let fundo = CreateSolidBrush(COLORREF(0x001E_1C1C));
        let realce = CreateSolidBrush(COLORREF(0x0050_4A4A));
        FillRect(dc, &cr, fundo);
        let sc = ui::scale(h);
        let fonte = CreateFontW(-(13.0 * sc) as i32, 0, 0, 0, 400, 0, 0, 0, DEFAULT_CHARSET.0 as u32, 0, 0, CLEARTYPE_QUALITY.0 as u32, 0, w!("Segoe UI"));
        let antiga = SelectObject(dc, fonte);
        SetBkMode(dc, TRANSPARENT);
        SetTextColor(dc, COLORREF(0x00F0_F0F0));
        for (k, c) in st.cands.iter().enumerate() {
            let r = c.celula;
            if st.escolha_hover == Some(k) {
                let m = (6.0 * sc) as i32;
                FillRect(dc, &RECT { left: r.left - m, top: r.top - m, right: r.right + m, bottom: r.bottom + m }, realce);
            }
            let lado = (48.0 * sc) as i32;
            if !c.icone.0.is_null() {
                let _ = DrawIconEx(dc, (r.left + r.right - lado) / 2, (r.top + r.bottom - lado) / 2, c.icone, lado, lado, 0, None, DI_NORMAL);
            }
            let mut t: Vec<u16> = c.titulo.encode_utf16().collect();
            let mut rt = RECT { top: r.bottom - (22.0 * sc) as i32, ..r };
            DrawTextW(dc, &mut t, &mut rt, DT_CENTER | DT_SINGLELINE | DT_VCENTER | DT_END_ELLIPSIS | DT_NOPREFIX);
        }
        SelectObject(dc, antiga);
        let _ = DeleteObject(fonte);
        let _ = DeleteObject(fundo);
        let _ = DeleteObject(realce);
        let _ = EndPaint(h, &ps);
    }
}
fn celula_em(l: LPARAM) -> Option<usize> {
    let (x, y) = (get_x_lparam(l), get_y_lparam(l));
    s().cands.iter().position(|c| x >= c.celula.left && x < c.celula.right && y >= c.celula.top && y < c.celula.bottom)
}
unsafe extern "system" fn escolha_proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match m {
        WM_PAINT => {
            pintar_escolha(h);
            return LRESULT(0);
        }
        WM_MOUSEMOVE => {
            let k = celula_em(l);
            if k != s().escolha_hover {
                s().escolha_hover = k;
                let _ = InvalidateRect(h, None, true);
            }
            return LRESULT(0);
        }
        WM_LBUTTONUP => {
            if let (Some(k), Some(_t)) = (celula_em(l), Trava::pegar()) {
                juntar(k);
            }
            return LRESULT(0);
        }
        // Esc desiste: a janela volta para a Mesa dela, como no Mac
        WM_KEYDOWN if w.0 == VK_ESCAPE.0 as usize => {
            if let Some(_t) = Trava::pegar() {
                sair(s().escolha_de);
            }
            return LRESULT(0);
        }
        _ => {}
    }
    DefWindowProcW(h, m, w, l)
}

// ---- o que foi mudado, em disco

fn arquivo() -> Option<std::path::PathBuf> {
    Some(std::path::PathBuf::from(std::env::var("APPDATA").ok()?).join("Shell").join("tela-cheia.txt"))
}
#[derive(PartialEq, Eq, Debug)]
struct Linha {
    h: isize,
    pid: u32,
    estilo: u32,
    mostrar: u32,
    r: [i32; 4],
    mesa: Option<(u128, u128)>,
}
fn escrever(l: &Linha) -> String {
    let (nova, origem) = l.mesa.unwrap_or((0, 0));
    format!("{} {} {} {} {} {} {} {} {nova:x} {origem:x}", l.h, l.pid, l.estilo, l.mostrar, l.r[0], l.r[1], l.r[2], l.r[3])
}
fn ler(t: &str) -> Option<Linha> {
    let p: Vec<&str> = t.split_whitespace().collect();
    if p.len() != 10 {
        return None;
    }
    let n = |k: usize| p[k].parse::<i64>().ok();
    let (nova, origem) = (u128::from_str_radix(p[8], 16).ok()?, u128::from_str_radix(p[9], 16).ok()?);
    Some(Linha { h: n(0)? as isize, pid: n(1)? as u32, estilo: n(2)? as u32, mostrar: n(3)? as u32, r: [n(4)? as i32, n(5)? as i32, n(6)? as i32, n(7)? as i32], mesa: (nova != 0).then_some((nova, origem)) })
}
fn gravar() {
    let Some(f) = arquivo() else { return };
    let mut t = String::new();
    for e in &s().espacos {
        let mesa = e.mesa.map(|(n, o)| (n.to_u128(), o.to_u128()));
        for j in &e.janelas {
            let r = j.antes.lugar.rcNormalPosition;
            t += &escrever(&Linha { h: j.h, pid: j.pid, estilo: j.antes.estilo, mostrar: j.antes.lugar.showCmd, r: [r.left, r.top, r.right, r.bottom], mesa });
            t.push('\n');
        }
    }
    if t.is_empty() {
        let _ = std::fs::remove_file(f);
    } else {
        let _ = std::fs::write(f, t);
    }
}
/// o Shell anterior morreu com janelas em tela cheia: devolve a moldura e apaga os Espaços que sobraram
fn recuperar() {
    let Some(f) = arquivo() else { return };
    let Ok(t) = std::fs::read_to_string(&f) else { return };
    for l in t.lines().filter_map(ler) {
        let h = hw(l.h);
        // o identificador de janela pode ter sido reaproveitado: só com o mesmo processo e a nossa marca
        if pid_de(h) != l.pid || !contem(h) {
            continue;
        }
        let mut lugar = WINDOWPLACEMENT { length: std::mem::size_of::<WINDOWPLACEMENT>() as u32, ..Default::default() };
        unsafe {
            let _ = GetWindowPlacement(h, &mut lugar);
        }
        lugar.showCmd = l.mostrar;
        lugar.rcNormalPosition = RECT { left: l.r[0], top: l.r[1], right: l.r[2], bottom: l.r[3] };
        if let Some((_, origem)) = l.mesa {
            mesas::levar(h, GUID::from_u128(origem));
        }
        despir(h, &Antes { estilo: l.estilo, lugar });
        log!("tela cheia: janela devolvida depois de o Shell fechar no meio");
    }
    for l in t.lines().filter_map(ler) {
        if let Some((nova, origem)) = l.mesa {
            mesas::apagar(GUID::from_u128(nova), GUID::from_u128(origem));
        }
    }
    let _ = std::fs::remove_file(f);
}

unsafe extern "system" fn msg_proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match m {
        WM_PEDIDO => {
            let Some(_t) = Trava::pegar() else { return LRESULT(0) };
            let alvo = HWND(w.0 as *mut _);
            let a = match l.0 {
                1 => Acao::Tela,
                2 => Acao::Esquerda,
                3 => Acao::Direita,
                _ => Acao::Alternar,
            };
            if !contem(alvo) {
                entrar(alvo, if a == Acao::Alternar { Acao::Tela } else { a });
            } else if a == Acao::Alternar {
                sair(alvo.0 as isize);
            }
            return LRESULT(0);
        }
        WM_TIMER if w.0 == T_TIQUE => {
            if let Some(_t) = Trava::pegar() {
                tique();
            }
            return LRESULT(0);
        }
        _ => {}
    }
    DefWindowProcW(h, m, w, l)
}

pub fn start(inst: HINSTANCE) {
    let st = s();
    unsafe {
        let classe = |nome: PCWSTR, proc_: WNDPROC| {
            RegisterClassW(&WNDCLASSW { lpfnWndProc: proc_, hInstance: inst, lpszClassName: nome, hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(), ..Default::default() });
        };
        classe(w!("ShellTelaCheia"), Some(msg_proc));
        classe(w!("ShellTelaCheiaTira"), Some(tira_proc));
        classe(w!("ShellTelaCheiaEscolha"), Some(escolha_proc));
        RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(divisor_proc), hInstance: inst, lpszClassName: w!("ShellTelaCheiaDivisor"), hCursor: LoadCursorW(None, IDC_SIZEWE).unwrap_or_default(), ..Default::default() });
        st.wnd = CreateWindowExW(WS_EX_TOOLWINDOW, w!("ShellTelaCheia"), w!(""), WS_POPUP, 0, 0, 0, 0, None, None, inst, None).unwrap_or_default();
        let camada = WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE;
        st.tira = CreateWindowExW(camada | WS_EX_NOREDIRECTIONBITMAP, w!("ShellTelaCheiaTira"), w!(""), WS_POPUP, 0, 0, 1, 1, None, None, inst, None).unwrap_or_default();
        st.tira_gpu.hwnd = st.tira;
        st.divisor = CreateWindowExW(camada, w!("ShellTelaCheiaDivisor"), w!(""), WS_POPUP, 0, 0, 1, 1, None, None, inst, None).unwrap_or_default();
        st.escolha = CreateWindowExW(WS_EX_TOPMOST | WS_EX_TOOLWINDOW, w!("ShellTelaCheiaEscolha"), w!(""), WS_POPUP, 0, 0, 1, 1, None, None, inst, None).unwrap_or_default();
        for x in [st.wnd, st.tira, st.divisor, st.escolha] {
            apps::ours().push(x);
        }
    }
    recuperar();
}
/// o Shell saindo (ou caindo): todas as janelas voltam ao que eram
pub fn stop() {
    soltar_cands();
    esconder_camadas();
    let espacos = std::mem::take(&mut s().espacos);
    // primeiro as molduras, que é o que não pode ficar para trás numa queda
    for j in espacos.iter().flat_map(|e| e.janelas.iter()).filter(|j| mesma(j)) {
        despir(hw(j.h), &j.antes);
    }
    for e in &espacos {
        if let Some((nova, origem)) = e.mesa {
            for j in &e.janelas {
                mesas::levar(hw(j.h), origem);
            }
            if mesas::atual() == Some(nova) {
                mesas::ir(origem);
            }
            mesas::apagar(nova, origem);
        }
    }
    if !espacos.is_empty() {
        gravar();
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn estilo_vai_e_volta() {
        let antes = (WS_OVERLAPPEDWINDOW | WS_VISIBLE | WS_MAXIMIZE).0;
        let cheio = estilo_cheio(antes);
        assert_eq!(cheio & (WS_CAPTION.0 | WS_THICKFRAME.0 | WS_MAXIMIZE.0), 0);
        assert_eq!(cheio & WS_MAXIMIZEBOX.0, WS_MAXIMIZEBOX.0);
        // o que mudou enquanto isso (desativada) fica; a barra e a moldura voltam
        let volta = estilo_de_volta(cheio | WS_DISABLED.0, antes);
        assert_eq!(volta, (WS_OVERLAPPEDWINDOW | WS_VISIBLE | WS_DISABLED).0);
        // quem não tinha barra continua sem
        assert_eq!(estilo_de_volta(0, WS_THICKFRAME.0), WS_THICKFRAME.0);
    }

    #[test]
    fn metades_cobrem_o_monitor() {
        let mon = RECT { left: -1920, top: 0, right: 0, bottom: 1080 };
        let (a, b) = metades(mon, 0.5, 12);
        assert_eq!((a.left, a.right, b.left, b.right), (-1920, -966, -954, 0));
        let (a, b) = metades(mon, 0.9, 12);
        assert_eq!((a.right + 12, b.right - b.left), (b.left, 474)); // nunca menos de um quarto
        assert_eq!((a.top, a.bottom, b.top, b.bottom), (0, 1080, 0, 1080));
    }

    #[test]
    fn grade_cabe_na_area() {
        for n in 1..=ESCOLHA_MAX {
            let g = grade(n, 960, 1080);
            assert_eq!(g.len(), n);
            for (i, a) in g.iter().enumerate() {
                assert!(a.left >= 0 && a.top >= 0 && a.right <= 960 && a.bottom <= 1080 && a.right > a.left && a.bottom > a.top, "{n}: {a:?}");
                for b in &g[i + 1..] {
                    assert!(a.right <= b.left || b.right <= a.left || a.bottom <= b.top || b.bottom <= a.top, "{n}: {a:?} {b:?}");
                }
            }
        }
        assert!(grade(0, 960, 1080).is_empty());
    }

    #[test]
    fn miniatura_sem_deformar() {
        let r = encaixar((1600, 900), RECT { left: 0, top: 0, right: 400, bottom: 400 });
        assert_eq!((r.left, r.top, r.right, r.bottom), (0, 87, 400, 312));
    }

    #[test]
    fn linha_vai_e_volta() {
        let l = Linha { h: 0x2051a, pid: 4242, estilo: 0x14CF_0000, mostrar: 3, r: [-8, 0, 1200, 900], mesa: Some((u128::MAX - 7, 9)) };
        assert_eq!(ler(&escrever(&l)), Some(l));
        let sem = Linha { h: 1, pid: 2, estilo: 3, mostrar: 1, r: [0; 4], mesa: None };
        assert_eq!(ler(&escrever(&sem)), Some(sem));
        assert_eq!(ler("1 2 3"), None);
    }

    /// numa janela de verdade: a moldura sai, a janela cobre o monitor e conta como tela cheia; ao sair volta igual
    #[test]
    fn janela_de_verdade_vai_e_volta() {
        unsafe {
            let h = CreateWindowExW(WINDOW_EX_STYLE(0), w!("STATIC"), w!("tela cheia"), WS_OVERLAPPEDWINDOW | WS_VISIBLE, 100, 120, 640, 480, None, None, None, None).unwrap();
            let j = guardar(h).unwrap();
            let mut antes = RECT::default();
            GetWindowRect(h, &mut antes).unwrap();
            let mon = monitor_de(h);
            assert!(vestir(h, mon));
            let mut r = RECT::default();
            GetWindowRect(h, &mut r).unwrap();
            assert_eq!(r, mon);
            assert!(contem(h) && principal::is_fullscreen(h));
            despir(h, &j.antes);
            GetWindowRect(h, &mut r).unwrap();
            assert_eq!(r, antes);
            assert!(!contem(h) && !principal::is_fullscreen(h));
            assert_eq!(GetWindowLongW(h, GWL_STYLE) as u32 & (WS_CAPTION.0 | WS_THICKFRAME.0), WS_CAPTION.0 | WS_THICKFRAME.0);
            let _ = DestroyWindow(h);
        }
    }
}
