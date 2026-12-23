//! Notas Adesivas (o Stickies do macOS): várias notas coloridas soltas na tela, cada uma na sua janela, com o
//! texto num RichEdit (fontes, negrito, itálico, sublinhado, listas, imagens, buscar e substituir). Lugar, cor e
//! estado em %APPDATA%\Shell\adesivos\notas.txt; o texto de cada nota em <id>.rtf ao lado.
//!
//!   WacOSStickies [--novo] [--dados <pasta>]
#![windows_subsystem = "windows"]

mod extras;

use std::ffi::c_void;
use std::path::PathBuf;

use comum::app2d::{self, *};
use comum::windows::core::*;
use comum::windows::Win32::Foundation::*;
use comum::windows::Win32::Graphics::Direct2D::Common::D2D_SIZE_U;
use comum::windows::Win32::Graphics::Direct2D::*;
use comum::windows::Win32::Graphics::Dwm::*;
use comum::windows::Win32::Graphics::Gdi::*;
use comum::windows::Win32::System::LibraryLoader::{GetModuleHandleW, LoadLibraryW};
use comum::windows::Win32::System::Threading::CreateMutexW;
use comum::windows::Win32::UI::Controls::RichEdit::*;
use comum::windows::Win32::UI::Controls::{EM_EMPTYUNDOBUFFER, EM_SETMODIFY};
use comum::windows::Win32::UI::HiDpi::GetDpiForWindow;
use comum::windows::Win32::UI::Input::KeyboardAndMouse::*;
use comum::windows::Win32::UI::Shell::*;
use comum::windows::Win32::UI::WindowsAndMessaging::*;
use comum::*;

const CLASSE: PCWSTR = w!("WacOSStickiesJanela");
const BARRA: f32 = 20.0;
const MARGEM: f32 = 5.0;
const TIMER_SALVAR: usize = 1;
const WM_MOSTRAR: u32 = WM_APP + 1;
const EN_CHANGE_CODE: u32 = 0x0300;

/// (nome, fundo, barra): as seis cores do Stickies
const CORES: [(&str, (u8, u8, u8), (u8, u8, u8)); 6] = [
    ("Amarelo", (254, 244, 156), (253, 235, 92)),
    ("Azul", (173, 244, 255), (123, 231, 250)),
    ("Verde", (178, 255, 161), (139, 243, 118)),
    ("Rosa", (255, 199, 199), (255, 166, 166)),
    ("Roxo", (182, 202, 255), (150, 175, 250)),
    ("Cinza", (238, 238, 238), (217, 217, 217)),
];

struct Nota {
    id: i32,
    h: HWND,
    edit: HWND,
    rt: Option<ID2D1HwndRenderTarget>,
    br: Option<ID2D1SolidColorBrush>,
    cor: usize,
    flutua: bool,
    translucida: bool,
    recolhida: bool,
    /// altura (px) antes de recolher
    altura: i32,
    suja: bool,
    /// o arquivo existe mas não abriu: nunca gravar por cima
    so_leitura: bool,
    /// o mouse está na barra: mostra quando a nota foi criada e editada
    mouse_na_barra: bool,
}

#[derive(Default)]
struct App {
    notas: Vec<Nota>,
    pasta: PathBuf,
    proximo: i32,
    saindo: bool,
    busca: Option<extras::Busca>,
    /// a nota onde a busca está
    ultima: HWND,
}
static A: Global<Option<App>> = Global::new(None);
fn a() -> &'static mut App {
    A.get().as_mut().unwrap()
}
fn nota(h: HWND) -> Option<&'static mut Nota> {
    a().notas.iter_mut().find(|n| n.h == h)
}

fn indice() -> PathBuf {
    a().pasta.join("notas.txt")
}
fn arquivo(id: i32) -> PathBuf {
    a().pasta.join(format!("{id}.rtf"))
}

fn escala(h: HWND) -> f32 {
    let d = unsafe { GetDpiForWindow(h) };
    if d == 0 {
        1.0
    } else {
        d as f32 / 96.0
    }
}

fn enviar(h: HWND, m: u32, w_: usize, l: isize) -> isize {
    unsafe { SendMessageW(h, m, WPARAM(w_), LPARAM(l)).0 }
}

// ---- RTF
struct Fluxo {
    dados: Vec<u8>,
    pos: usize,
}
unsafe extern "system" fn ler_cb(cookie: usize, buf: *mut u8, cb: i32, lido: *mut i32) -> u32 {
    let f = &mut *(cookie as *mut Fluxo);
    let n = (cb.max(0) as usize).min(f.dados.len() - f.pos);
    std::ptr::copy_nonoverlapping(f.dados.as_ptr().add(f.pos), buf, n);
    f.pos += n;
    *lido = n as i32;
    0
}
unsafe extern "system" fn gravar_cb(cookie: usize, buf: *mut u8, cb: i32, gravado: *mut i32) -> u32 {
    let f = &mut *(cookie as *mut Fluxo);
    f.dados.extend_from_slice(std::slice::from_raw_parts(buf, cb.max(0) as usize));
    *gravado = cb;
    0
}
fn por_rtf(edit: HWND, dados: Vec<u8>) {
    let mut f = Fluxo { dados, pos: 0 };
    let mut es = EDITSTREAM { dwCookie: &mut f as *mut _ as usize, dwError: 0, pfnCallback: Some(ler_cb) };
    enviar(edit, EM_STREAMIN, SF_RTF as usize, &mut es as *mut _ as isize);
}
fn tirar_rtf(edit: HWND) -> Option<Vec<u8>> {
    let mut f = Fluxo { dados: Vec::new(), pos: 0 };
    let mut es = EDITSTREAM { dwCookie: &mut f as *mut _ as usize, dwError: 0, pfnCallback: Some(gravar_cb) };
    enviar(edit, EM_STREAMOUT, SF_RTF as usize, &mut es as *mut _ as isize);
    (es.dwError == 0 && !f.dados.is_empty()).then_some(f.dados)
}
fn texto_de(edit: HWND) -> String {
    unsafe {
        let n = GetWindowTextLengthW(edit);
        let mut b = vec![0u16; n as usize + 1];
        GetWindowTextW(edit, &mut b);
        from_w(&b)
    }
}

// ---- gravação
fn linha(n: &Nota) -> String {
    let mut r = RECT::default();
    unsafe {
        let mut wp = WINDOWPLACEMENT { length: std::mem::size_of::<WINDOWPLACEMENT>() as u32, ..Default::default() };
        if IsIconic(n.h).as_bool() && GetWindowPlacement(n.h, &mut wp).is_ok() {
            r = wp.rcNormalPosition;
        } else {
            let _ = GetWindowRect(n.h, &mut r);
        }
    }
    let alt = if n.recolhida { n.altura } else { r.bottom - r.top };
    format!("N\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}", n.id, r.left, r.top, r.right - r.left, alt, n.cor, n.flutua as u8, n.translucida as u8, n.recolhida as u8)
}
fn salvar_indice() {
    let mut out = vec!["# Notas Adesivas do WacOS: N id x y largura altura cor flutua translúcida recolhida".to_string()];
    out.extend(a().notas.iter().map(linha));
    write_lines(&indice(), &out);
}
/// false: o texto de alguma nota não foi para o disco
fn salvar() -> bool {
    let mut ok = true;
    for n in &mut a().notas {
        if !n.suja || n.so_leitura {
            continue;
        }
        let gravou = tirar_rtf(n.edit).is_some_and(|d| comum::ajustes::gravar_texto_atomico_sem_trava(&arquivo(n.id), &d).is_ok());
        if gravou {
            n.suja = false;
        } else {
            ok = false;
        }
    }
    salvar_indice();
    ok
}

fn aplicar_estado(n: &Nota) {
    unsafe {
        let z = if n.flutua { HWND_TOPMOST } else { HWND_NOTOPMOST };
        let _ = SetWindowPos(n.h, z, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
        let ex = GetWindowLongW(n.h, GWL_EXSTYLE) as u32;
        if n.translucida {
            SetWindowLongW(n.h, GWL_EXSTYLE, (ex | WS_EX_LAYERED.0) as i32);
            let _ = SetLayeredWindowAttributes(n.h, COLORREF(0), 190, LWA_ALPHA);
        } else if ex & WS_EX_LAYERED.0 != 0 {
            SetWindowLongW(n.h, GWL_EXSTYLE, (ex & !WS_EX_LAYERED.0) as i32);
            let _ = RedrawWindow(n.h, None, None, RDW_ERASE | RDW_INVALIDATE | RDW_FRAME | RDW_ALLCHILDREN);
        }
        let (r, g, b) = CORES[n.cor].1;
        enviar(n.edit, EM_SETBKGNDCOLOR, 0, colorref(r, g, b).0 as isize);
        let _ = InvalidateRect(n.h, None, FALSE);
    }
}

fn leiaute(n: &Nota) {
    let mut r = RECT::default();
    unsafe {
        let _ = GetClientRect(n.h, &mut r);
        let s_ = escala(n.h);
        let (m, topo) = ((MARGEM * s_).round() as i32, (BARRA * s_).round() as i32);
        let _ = ShowWindow(n.edit, if n.recolhida { SW_HIDE } else { SW_SHOWNA });
        let _ = MoveWindow(n.edit, m, topo, (r.right - 2 * m).max(1), (r.bottom - topo - m).max(1), TRUE);
    }
}

struct Nova {
    id: i32,
    r: Option<RECT>,
    cor: usize,
    flutua: bool,
    translucida: bool,
    recolhida: bool,
}

fn criar(d: Nova) -> Option<HWND> {
    unsafe {
        let inst = GetModuleHandleW(None).ok()?;
        let mut cur = POINT::default();
        let _ = GetCursorPos(&mut cur);
        let mut mi = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
        let _ = GetMonitorInfoW(MonitorFromPoint(cur, MONITOR_DEFAULTTOPRIMARY), &mut mi);
        let k = comum::windows::Win32::UI::HiDpi::GetDpiForSystem() as f32 / 96.0;
        // as notas novas descem em escada, a partir do canto de cima à esquerda
        let passo = ((a().notas.len() % 8) as f32 * 26.0 * k) as i32;
        let w_alt = ((300.0 * k) as i32, (240.0 * k) as i32);
        let mut r = d.r.unwrap_or(RECT {
            left: mi.rcWork.left + (60.0 * k) as i32 + passo,
            top: mi.rcWork.top + (60.0 * k) as i32 + passo,
            right: mi.rcWork.left + (60.0 * k) as i32 + passo + w_alt.0,
            bottom: mi.rcWork.top + (60.0 * k) as i32 + passo + w_alt.1,
        });
        // monitor que não existe mais: volta para a tela
        let meio = POINT { x: (r.left + r.right) / 2, y: r.top + 10 };
        if MonitorFromPoint(meio, MONITOR_DEFAULTTONULL).0.is_null() {
            let (w_, h_) = (r.right - r.left, r.bottom - r.top);
            r = RECT { left: mi.rcWork.left + passo + 40, top: mi.rcWork.top + passo + 40, right: mi.rcWork.left + passo + 40 + w_, bottom: mi.rcWork.top + passo + 40 + h_ };
        }
        let altura = r.bottom - r.top;
        let h = CreateWindowExW(
            WS_EX_APPWINDOW,
            CLASSE,
            pc(&wz(&tr("Notas Adesivas"))),
            WS_POPUP | WS_CLIPCHILDREN | WS_MINIMIZEBOX,
            r.left,
            r.top,
            r.right - r.left,
            altura,
            None,
            None,
            inst,
            None,
        )
        .ok()?;
        let st = WS_CHILD | WS_VISIBLE | WINDOW_STYLE((ES_MULTILINE | ES_AUTOVSCROLL | ES_NOHIDESEL | ES_WANTRETURN) as u32);
        let edit = CreateWindowExW(WINDOW_EX_STYLE(0), MSFTEDIT_CLASS, w!(""), st, 0, 0, 10, 10, h, None, inst, None).ok()?;
        // texto simples colado mantém a fonte da nota
        enviar(edit, EM_EXLIMITTEXT, 0, 64 * 1024 * 1024);
        let mut cf = CHARFORMAT2W::default();
        cf.Base.cbSize = std::mem::size_of::<CHARFORMAT2W>() as u32;
        cf.Base.dwMask = CFM_FACE | CFM_SIZE | CFM_COLOR;
        cf.Base.dwEffects = CFE_EFFECTS(0);
        cf.Base.crTextColor = COLORREF(0);
        let padrao = extras::padrao();
        cf.Base.yHeight = padrao.tamanho * 20;
        let fonte = if !padrao.fonte.is_empty() { padrao.fonte.as_str() } else if has_font("Helvetica") { "Helvetica" } else { "Arial" };
        let face: Vec<u16> = fonte.encode_utf16().take(31).collect();
        cf.Base.szFaceName[..face.len()].copy_from_slice(&face);
        enviar(edit, EM_SETCHARFORMAT, SCF_DEFAULT as usize, &cf as *const _ as isize);
        enviar(edit, EM_SETCHARFORMAT, SCF_ALL as usize, &cf as *const _ as isize);
        let mut so_leitura = false;
        match std::fs::read(arquivo(d.id)) {
            Ok(dados) => por_rtf(edit, dados),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(_) => so_leitura = true,
        }
        if so_leitura {
            let _ = EnableWindow(edit, FALSE);
        }
        enviar(edit, EM_SETMODIFY, 0, 0);
        enviar(edit, EM_EMPTYUNDOBUFFER, 0, 0);
        let _ = SetWindowSubclass(edit, Some(sub_edit), 1, 0);
        // cantos quase retos, como no Mac (Windows 11)
        let canto = DWMWCP_ROUNDSMALL;
        let _ = DwmSetWindowAttribute(h, DWMWA_WINDOW_CORNER_PREFERENCE, &canto as *const _ as *const c_void, 4);
        a().notas.push(Nota { id: d.id, h, edit, rt: None, br: None, cor: d.cor.min(CORES.len() - 1), flutua: d.flutua, translucida: d.translucida, recolhida: false, altura, suja: false, so_leitura, mouse_na_barra: false });
        DragAcceptFiles(edit, true);
        let n = nota(h)?;
        leiaute(n);
        aplicar_estado(n);
        enviar(edit, EM_SETEVENTMASK, 0, ENM_CHANGE as isize);
        let _ = ShowWindow(h, SW_SHOWNORMAL);
        if d.recolhida {
            recolher(h);
        }
        Some(h)
    }
}

fn nova_nota(cor: usize) {
    let id = a().proximo;
    a().proximo += 1;
    let p = extras::padrao();
    if let Some(h) = criar(Nova { id, r: None, cor, flutua: p.flutua, translucida: p.translucida, recolhida: false }) {
        if let Some(n) = nota(h) {
            n.suja = true;
            unsafe {
                let _ = SetForegroundWindow(h);
                let _ = SetFocus(n.edit);
            }
        }
        salvar();
    }
}

fn recolher(h: HWND) {
    let Some(n) = nota(h) else { return };
    let mut r = RECT::default();
    unsafe {
        let _ = GetWindowRect(h, &mut r);
    }
    let barra = (BARRA * escala(h)).round() as i32;
    let alvo = if n.recolhida {
        n.recolhida = false;
        n.altura.max(barra * 3)
    } else {
        n.altura = r.bottom - r.top;
        n.recolhida = true;
        barra
    };
    unsafe {
        let _ = SetWindowPos(h, None, 0, 0, r.right - r.left, alvo, SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE);
        if !n.recolhida {
            let _ = SetFocus(n.edit);
        }
        let _ = InvalidateRect(h, None, FALSE);
    }
    leiaute(n);
}

/// o X: apaga a nota (o texto vai para a Lixeira)
fn fechar_nota(h: HWND) {
    let Some(n) = nota(h) else { return };
    let tem_texto = !texto_de(n.edit).trim().is_empty() || n.so_leitura;
    if tem_texto {
        let t = wz(&tr("Apagar esta nota? O texto vai para a Lixeira."));
        let c = wz(&tr("Notas Adesivas"));
        if unsafe { MessageBoxW(h, pc(&t), pc(&c), MB_OKCANCEL | MB_ICONWARNING) } != IDOK {
            return;
        }
        if !n.so_leitura {
            n.suja = true;
            salvar();
        }
    }
    let Some(i) = a().notas.iter().position(|n| n.h == h) else { return };
    let n = a().notas.remove(i);
    let f = arquivo(n.id);
    if tem_texto {
        para_a_lixeira(&f);
    } else {
        let _ = std::fs::remove_file(&f);
    }
    salvar_indice();
    unsafe {
        let _ = DestroyWindow(n.h);
        if a().notas.is_empty() {
            PostQuitMessage(0);
        }
    }
}

fn para_a_lixeira(p: &std::path::Path) {
    let mut de: Vec<u16> = w(&p.to_string_lossy());
    de.extend([0, 0]);
    let mut op = SHFILEOPSTRUCTW {
        wFunc: FO_DELETE,
        pFrom: PCWSTR(de.as_ptr()),
        fFlags: (FOF_ALLOWUNDO | FOF_NOCONFIRMATION | FOF_NOERRORUI | FOF_SILENT).0 as u16,
        ..Default::default()
    };
    unsafe {
        let _ = SHFileOperationW(&mut op);
    }
}

/// sair: grava tudo; se não der, pergunta antes de perder
fn sair() {
    if a().saindo {
        return;
    }
    if !salvar() {
        let t = wz(&tr("Não foi possível salvar as notas. Sair assim mesmo?"));
        let c = wz(&tr("Notas Adesivas"));
        if unsafe { MessageBoxW(None, pc(&t), pc(&c), MB_OKCANCEL | MB_ICONERROR) } != IDOK {
            return;
        }
    }
    a().saindo = true;
    unsafe {
        PostQuitMessage(0);
    }
}

// ---- formatação
fn alternar_efeito(edit: HWND, mascara: CFM_MASK, efeito: CFE_EFFECTS) {
    let mut cf = CHARFORMAT2W::default();
    cf.Base.cbSize = std::mem::size_of::<CHARFORMAT2W>() as u32;
    enviar(edit, EM_GETCHARFORMAT, SCF_SELECTION as usize, &mut cf as *mut _ as isize);
    let ligado = cf.Base.dwEffects.0 & efeito.0 != 0 && cf.Base.dwMask.0 & mascara.0 != 0;
    cf.Base.dwMask = mascara;
    cf.Base.dwEffects = if ligado { CFE_EFFECTS(0) } else { efeito };
    enviar(edit, EM_SETCHARFORMAT, SCF_SELECTION as usize, &cf as *const _ as isize);
}
fn mudar_tamanho(edit: HWND, delta: i32) {
    let mut cf = CHARFORMAT2W::default();
    cf.Base.cbSize = std::mem::size_of::<CHARFORMAT2W>() as u32;
    enviar(edit, EM_GETCHARFORMAT, SCF_SELECTION as usize, &mut cf as *mut _ as isize);
    let novo = (cf.Base.yHeight / 20 + delta).clamp(8, 72);
    cf.Base.dwMask = CFM_SIZE;
    cf.Base.yHeight = novo * 20;
    enviar(edit, EM_SETCHARFORMAT, SCF_SELECTION as usize, &cf as *const _ as isize);
}
fn marcar_suja(h: HWND) {
    if let Some(n) = nota(h) {
        n.suja = true;
        unsafe {
            SetTimer(h, TIMER_SALVAR, 800, None);
        }
    }
}

fn menu(h: HWND, no_texto: bool, p: POINT) {
    let Some(n) = nota(h) else { return };
    let (edit, cor, flutua, transl, recolhida) = (n.edit, n.cor, n.flutua, n.translucida, n.recolhida);
    unsafe {
        let Ok(m) = CreatePopupMenu() else { return };
        if no_texto {
            append_menu(m, MF_STRING, 1, &tr("Recortar\tCtrl+X"));
            append_menu(m, MF_STRING, 2, &tr("Copiar\tCtrl+C"));
            append_menu(m, MF_STRING, 3, &tr("Colar\tCtrl+V"));
            let _ = AppendMenuW(m, MF_SEPARATOR, 0, None);
            append_menu(m, MF_STRING, 4, &tr("Negrito\tCtrl+B"));
            append_menu(m, MF_STRING, 5, &tr("Itálico\tCtrl+I"));
            append_menu(m, MF_STRING, 6, &tr("Sublinhado\tCtrl+U"));
            append_menu(m, MF_STRING, 7, &tr("Fontes…\tCtrl+T"));
            let _ = AppendMenuW(m, MF_SEPARATOR, 0, None);
            append_menu(m, MF_STRING, 40, &tr("Lista com Marcadores\tCtrl+Shift+8"));
            append_menu(m, MF_STRING, 41, &tr("Lista Numerada\tCtrl+Shift+7"));
            append_menu(m, MF_STRING, 42, &tr("Inserir Imagem…"));
            let _ = AppendMenuW(m, MF_SEPARATOR, 0, None);
        }
        append_menu(m, MF_STRING, 10, &tr("Nova Nota\tCtrl+N"));
        for (i, c) in CORES.iter().enumerate() {
            append_menu(m, if i == cor { MF_CHECKED } else { MF_STRING }, 20 + i, &format!("{}\tCtrl+{}", tr(c.0), i + 1));
        }
        let _ = AppendMenuW(m, MF_SEPARATOR, 0, None);
        let marca = |on: bool| if on { MF_CHECKED } else { MF_STRING };
        append_menu(m, marca(flutua), 30, &tr("Flutuar por Cima"));
        append_menu(m, marca(transl), 31, &tr("Janela Translúcida"));
        append_menu(m, marca(recolhida), 32, &tr("Recolher\tCtrl+M"));
        let _ = AppendMenuW(m, MF_SEPARATOR, 0, None);
        append_menu(m, MF_STRING, 43, &tr("Buscar e Substituir…\tCtrl+F"));
        append_menu(m, MF_STRING, 44, &tr("Importar…"));
        append_menu(m, MF_STRING, 45, &tr("Exportar…"));
        if let Ok(sub) = CreatePopupMenu() {
            append_menu(sub, MF_STRING, 50, &tr("Por Cor"));
            append_menu(sub, MF_STRING, 51, &tr("Por Título"));
            append_menu(sub, MF_STRING, 52, &tr("Por Posição na Tela"));
            // o submenu é destruído junto com o menu
            let _ = AppendMenuW(m, MF_POPUP, sub.0 as usize, pc(&wz(&tr("Organizar"))));
        }
        append_menu(m, MF_STRING, 46, &tr("Usar como Padrão"));
        let _ = AppendMenuW(m, MF_SEPARATOR, 0, None);
        append_menu(m, MF_STRING, 33, &tr("Apagar Nota\tCtrl+W"));
        append_menu(m, MF_STRING, 34, &tr("Encerrar Notas Adesivas\tCtrl+Q"));
        let _ = SetForegroundWindow(h);
        let r = TrackPopupMenu(m, TPM_RETURNCMD | TPM_RIGHTBUTTON, p.x, p.y, 0, h, None).0;
        let _ = DestroyMenu(m);
        comando(h, edit, r as u32);
    }
}

fn comando(h: HWND, edit: HWND, c: u32) {
    match c {
        1 => {
            enviar(edit, WM_CUT, 0, 0);
        }
        2 => {
            enviar(edit, WM_COPY, 0, 0);
        }
        3 => {
            enviar(edit, WM_PASTE, 0, 0);
        }
        4 => alternar_efeito(edit, CFM_BOLD, CFE_BOLD),
        5 => alternar_efeito(edit, CFM_ITALIC, CFE_ITALIC),
        6 => alternar_efeito(edit, CFM_UNDERLINE, CFE_UNDERLINE),
        10 => {
            let cor = extras::cor_padrao().unwrap_or_else(|| nota(h).map(|n| n.cor).unwrap_or(0));
            nova_nota(cor);
        }
        20..=25 => {
            if let Some(n) = nota(h) {
                n.cor = (c - 20) as usize;
                aplicar_estado(n);
                salvar_indice();
            }
        }
        30 | 31 => {
            if let Some(n) = nota(h) {
                if c == 30 {
                    n.flutua = !n.flutua;
                } else {
                    n.translucida = !n.translucida;
                }
                aplicar_estado(n);
                salvar_indice();
            }
        }
        32 => {
            recolher(h);
            salvar_indice();
        }
        33 => fechar_nota(h),
        34 => sair(),
        7 => extras::escolher_fonte(h, edit),
        40 => extras::lista(h, edit, false),
        41 => extras::lista(h, edit, true),
        42 => extras::escolher_imagem(h, edit),
        43 => {
            a().ultima = h;
            extras::abrir_busca(h);
        }
        44 => extras::importar(nota(h).map(|n| n.cor).unwrap_or(0)),
        45 => extras::exportar(edit),
        46 => extras::usar_como_padrao(h),
        50..=52 => extras::organizar(c - 50),
        _ => {}
    }
}

extern "system" fn sub_edit(h: HWND, m: u32, w_: WPARAM, l: LPARAM, _: usize, _: usize) -> LRESULT {
    unsafe {
        if m == WM_CONTEXTMENU {
            let mut p = POINT { x: get_x_lparam(l), y: get_y_lparam(l) };
            if p.x == -1 && p.y == -1 {
                let _ = GetCursorPos(&mut p);
            }
            if let Ok(pai) = GetParent(h) {
                menu(pai, true, p);
            }
            return LRESULT(0);
        }
        if m == WM_DROPFILES {
            let d = HDROP(w_.0 as *mut _);
            let mut v = Vec::new();
            for i in 0..DragQueryFileW(d, u32::MAX, None) {
                let mut b = [0u16; 1024];
                let n = DragQueryFileW(d, i, Some(&mut b)) as usize;
                v.push(PathBuf::from(from_w(&b[..n])));
            }
            DragFinish(d);
            if let Ok(pai) = GetParent(h) {
                for p in v.iter().filter(|p| extras::e_imagem(p)) {
                    extras::inserir_imagem(pai, h, p);
                }
            }
            return LRESULT(0);
        }
        DefSubclassProc(h, m, w_, l)
    }
}

/// "Criada: …  Editada: …" a partir das datas do arquivo
fn datas(id: i32) -> String {
    let Ok(m) = std::fs::metadata(arquivo(id)) else { return String::new() };
    let quando = |t: std::io::Result<std::time::SystemTime>| t.ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map(|d| due_text(d.as_secs() as i64 / 60, true));
    match (quando(m.created()), quando(m.modified())) {
        (Some(c), Some(e)) => format!("{}: {c}  ·  {}: {e}", tr("Criada"), tr("Editada")),
        _ => String::new(),
    }
}

fn pintar(h: HWND) {
    let Some(n) = nota(h) else { return };
    unsafe {
        let mut r = RECT::default();
        let _ = GetClientRect(h, &mut r);
        let dpi = GetDpiForWindow(h) as f32;
        if n.rt.is_none() {
            let props = D2D1_RENDER_TARGET_PROPERTIES { dpiX: dpi, dpiY: dpi, ..Default::default() };
            let hp = D2D1_HWND_RENDER_TARGET_PROPERTIES {
                hwnd: h,
                pixelSize: D2D_SIZE_U { width: r.right.max(1) as u32, height: r.bottom.max(1) as u32 },
                presentOptions: D2D1_PRESENT_OPTIONS_NONE,
            };
            if let Ok(t) = d2d().CreateHwndRenderTarget(&props, &hp) {
                n.br = t.CreateSolidColorBrush(&col(0.0, 0.0, 0.0, 1.0), None).ok();
                n.rt = Some(t);
            }
        }
        let (Some(t), Some(b)) = (&n.rt, &n.br) else { return };
        let _ = t.Resize(&D2D_SIZE_U { width: r.right.max(1) as u32, height: r.bottom.max(1) as u32 });
        t.SetDpi(dpi, dpi);
        app2d::s().rt = t.cast().ok();
        app2d::s().br = Some(b.clone());
        t.BeginDraw();
        let (w_, alt) = (r.right as f32 * 96.0 / dpi, r.bottom as f32 * 96.0 / dpi);
        let (_, fundo, barra) = CORES[n.cor];
        let cor = |c: (u8, u8, u8)| rgb(c.0 as i32, c.1 as i32, c.2 as i32, 1.0);
        clear(cor(fundo));
        fill(rf(0.0, 0.0, w_, BARRA), cor(barra), 0.0);
        stroke_rect(rf(0.25, 0.25, w_ - 0.25, alt - 0.25), rgb(0, 0, 0, 0.18), 0.0, 0.5);
        let ativa = GetForegroundWindow() == h;
        let tinta = rgb(0, 0, 0, if ativa { 0.55 } else { 0.0 });
        // fechar (quadradinho à esquerda)
        stroke_rect(rf(6.0, 5.0, 16.0, 15.0), tinta, 0.0, 1.0);
        // recolher (dois traços) e flutuar (triângulo cheio/vazio) à direita
        line(pt(w_ - 16.0, 8.0), pt(w_ - 6.0, 8.0), tinta, 1.0);
        line(pt(w_ - 16.0, 12.0), pt(w_ - 6.0, 12.0), tinta, 1.0);
        let fl = rf(w_ - 32.0, 5.0, w_ - 22.0, 15.0);
        stroke_rect(fl, tinta, 0.0, 1.0);
        if n.flutua {
            fill(rf(fl.left + 2.0, fl.top + 2.0, fl.right - 2.0, fl.bottom - 2.0), tinta, 0.0);
        }
        if n.mouse_na_barra && !n.recolhida {
            text(&datas(n.id), &fmt_wa(9.5, comum::windows::Win32::Graphics::DirectWrite::DWRITE_FONT_WEIGHT_NORMAL, comum::windows::Win32::Graphics::DirectWrite::DWRITE_TEXT_ALIGNMENT_CENTER), rf(20.0, 0.0, w_ - 36.0, BARRA), rgb(0, 0, 0, 0.7));
        }
        if n.recolhida {
            let t_ = texto_de(n.edit);
            let l1 = t_.lines().map(str::trim).find(|l| !l.is_empty()).unwrap_or_default();
            text(l1, &fmt_wa(11.0, comum::windows::Win32::Graphics::DirectWrite::DWRITE_FONT_WEIGHT_NORMAL, comum::windows::Win32::Graphics::DirectWrite::DWRITE_TEXT_ALIGNMENT_CENTER), rf(20.0, 0.0, w_ - 36.0, BARRA), rgb(0, 0, 0, 0.8));
        }
        if let Err(e) = t.EndDraw(None, None) {
            if e.code() == D2DERR_RECREATE_TARGET {
                n.rt = None;
                n.br = None;
                let _ = InvalidateRect(h, None, FALSE);
            }
        }
        app2d::s().rt = None;
        app2d::s().br = None;
    }
}

extern "system" fn proc_(h: HWND, m: u32, w_: WPARAM, l: LPARAM) -> LRESULT {
    unsafe {
        if m >= 0xC000 && m == extras::mensagem_de_busca() {
            extras::tratar_busca(l);
            return LRESULT(0);
        }
        match m {
            WM_PAINT => {
                let mut ps = PAINTSTRUCT::default();
                let _ = BeginPaint(h, &mut ps);
                pintar(h);
                let _ = EndPaint(h, &ps);
                return LRESULT(0);
            }
            WM_ERASEBKGND => return LRESULT(1),
            // bordas para redimensionar e a barra para arrastar
            WM_NCHITTEST => {
                let mut p = POINT { x: get_x_lparam(l), y: get_y_lparam(l) };
                let _ = ScreenToClient(h, &mut p);
                let mut r = RECT::default();
                let _ = GetClientRect(h, &mut r);
                let s_ = escala(h);
                let m_ = (MARGEM * s_) as i32 + 1;
                let recolhida = nota(h).is_some_and(|n| n.recolhida);
                let (x, y) = (p.x as f32 / s_, p.y as f32 / s_);
                let wd = r.right as f32 / s_;
                let no_botao = y < BARRA && (x < 20.0 || x > wd - 36.0);
                if no_botao {
                    return LRESULT(HTCLIENT as isize);
                }
                if !recolhida {
                    let (esq, dir, cima, baixo) = (p.x < m_, p.x >= r.right - m_, p.y < 3, p.y >= r.bottom - m_);
                    let cod = match (esq, dir, cima, baixo) {
                        (true, _, true, _) => Some(HTTOPLEFT),
                        (_, true, true, _) => Some(HTTOPRIGHT),
                        (true, _, _, true) => Some(HTBOTTOMLEFT),
                        (_, true, _, true) => Some(HTBOTTOMRIGHT),
                        (true, ..) => Some(HTLEFT),
                        (_, true, ..) => Some(HTRIGHT),
                        (_, _, true, _) => Some(HTTOP),
                        (_, _, _, true) => Some(HTBOTTOM),
                        _ => None,
                    };
                    if let Some(c) = cod {
                        return LRESULT(c as isize);
                    }
                }
                return LRESULT(if y < BARRA { HTCAPTION } else { HTCLIENT } as isize);
            }
            WM_NCMOUSEMOVE => {
                if let Some(n) = nota(h) {
                    if !n.mouse_na_barra && w_.0 == HTCAPTION as usize {
                        n.mouse_na_barra = true;
                        let mut tm = TRACKMOUSEEVENT { cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE | TME_NONCLIENT, hwndTrack: h, dwHoverTime: 0 };
                        let _ = TrackMouseEvent(&mut tm);
                        let _ = InvalidateRect(h, None, FALSE);
                    }
                }
            }
            WM_NCMOUSELEAVE => {
                if let Some(n) = nota(h) {
                    n.mouse_na_barra = false;
                    let _ = InvalidateRect(h, None, FALSE);
                }
            }
            WM_NCLBUTTONDBLCLK => {
                if w_.0 == HTCAPTION as usize {
                    recolher(h);
                    salvar_indice();
                }
                return LRESULT(0);
            }
            WM_NCRBUTTONUP => {
                menu(h, false, POINT { x: get_x_lparam(l), y: get_y_lparam(l) });
                return LRESULT(0);
            }
            WM_LBUTTONUP => {
                let s_ = escala(h);
                let (x, y) = (get_x_lparam(l) as f32 / s_, get_y_lparam(l) as f32 / s_);
                let mut r = RECT::default();
                let _ = GetClientRect(h, &mut r);
                let wd = r.right as f32 / s_;
                if y < BARRA {
                    let edit = nota(h).map(|n| n.edit).unwrap_or_default();
                    if x < 20.0 {
                        comando(h, edit, 33);
                    } else if x > wd - 20.0 {
                        comando(h, edit, 32);
                    } else if x > wd - 36.0 {
                        comando(h, edit, 30);
                    }
                }
                return LRESULT(0);
            }
            WM_GETMINMAXINFO => {
                let mm = &mut *(l.0 as *mut MINMAXINFO);
                let s_ = escala(h);
                let recolhida = nota(h).is_some_and(|n| n.recolhida);
                mm.ptMinTrackSize = POINT { x: (120.0 * s_) as i32, y: if recolhida { (BARRA * s_) as i32 } else { (70.0 * s_) as i32 } };
                return LRESULT(0);
            }
            WM_SIZE => {
                if let Some(n) = nota(h) {
                    leiaute(n);
                    let _ = InvalidateRect(h, None, FALSE);
                }
                return LRESULT(0);
            }
            WM_DPICHANGED => {
                let r = &*(l.0 as *const RECT);
                let _ = SetWindowPos(h, None, r.left, r.top, r.right - r.left, r.bottom - r.top, SWP_NOZORDER | SWP_NOACTIVATE);
                return LRESULT(0);
            }
            WM_EXITSIZEMOVE => {
                salvar_indice();
                return LRESULT(0);
            }
            WM_ACTIVATE => {
                if loword(w_.0) != 0 {
                    a().ultima = h;
                }
                let _ = InvalidateRect(h, None, FALSE);
                if loword(w_.0) != 0 && hiword(w_.0) == 0 {
                    if let Some(n) = nota(h) {
                        if !n.recolhida {
                            let _ = SetFocus(n.edit);
                        }
                    }
                    return LRESULT(0);
                }
            }
            WM_COMMAND => {
                if hiword(w_.0) == EN_CHANGE_CODE && nota(h).is_some_and(|n| n.edit.0 as isize == l.0) {
                    marcar_suja(h);
                    return LRESULT(0);
                }
            }
            WM_TIMER => {
                if w_.0 == TIMER_SALVAR {
                    let _ = KillTimer(h, TIMER_SALVAR);
                    salvar();
                }
                return LRESULT(0);
            }
            WM_MOSTRAR => {
                for n in &a().notas {
                    if IsIconic(n.h).as_bool() {
                        let _ = ShowWindow(n.h, SW_RESTORE);
                    }
                    let _ = SetWindowPos(n.h, HWND_TOP, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_SHOWWINDOW);
                }
                let _ = SetForegroundWindow(h);
                if w_.0 == 1 {
                    let cor = nota(h).map(|n| n.cor).unwrap_or(0);
                    nova_nota(cor);
                }
                return LRESULT(0);
            }
            // o Fechar do Windows (barra de tarefas, instalador, Alt+F4) encerra o app sem apagar nota nenhuma
            WM_CLOSE => {
                sair();
                return LRESULT(0);
            }
            WM_QUERYENDSESSION => {
                salvar();
                return LRESULT(1);
            }
            _ => {}
        }
        DefWindowProcW(h, m, w_, l)
    }
}

/// linhas do índice -> notas a criar
fn ler_linha(l: &str) -> Option<Nova> {
    let f = split(l);
    if f.len() < 10 || f[0] != "N" {
        return None;
    }
    let n = |i: usize| f[i].parse::<i32>().ok();
    let (x, y, w_, h_) = (n(2)?, n(3)?, n(4)?, n(5)?);
    Some(Nova {
        id: n(1)?,
        r: Some(RECT { left: x, top: y, right: x.saturating_add(w_.max(100)), bottom: y.saturating_add(h_.max(60)) }),
        cor: n(6)?.clamp(0, 5) as usize,
        flutua: f[7] == "1",
        translucida: f[8] == "1",
        recolhida: f[9] == "1",
    })
}

fn main() {
    if !app2d::init() {
        std::process::exit(1);
    }
    let pasta = arg_valor("--dados").map(PathBuf::from).unwrap_or_else(|| data_path("adesivos"));
    let novo = tem_arg("--novo");
    unsafe {
        // uma cópia só: a segunda traz as notas para a frente
        let _um = CreateMutexW(None, true, w!("WacOSStickiesUmaJanela"));
        if GetLastError() == ERROR_ALREADY_EXISTS {
            if let Ok(h) = FindWindowW(CLASSE, PCWSTR::null()) {
                let mut pid = 0u32;
                GetWindowThreadProcessId(h, Some(&mut pid));
                let _ = AllowSetForegroundWindow(pid);
                let _ = PostMessageW(h, WM_MOSTRAR, WPARAM(novo as usize), LPARAM(0));
            }
            return;
        }
        let _ = LoadLibraryW(w!("Msftedit.dll"));
        let Ok(inst) = GetModuleHandleW(None) else { std::process::exit(1) };
        let wc = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            style: CS_DROPSHADOW,
            lpfnWndProc: Some(proc_),
            hInstance: inst.into(),
            lpszClassName: CLASSE,
            hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
            hIcon: LoadIconW(inst, PCWSTR(1 as *const u16)).unwrap_or_default(),
            ..Default::default()
        };
        RegisterClassExW(&wc);
    }
    comum::ctxmenu::init();
    *A.get() = Some(App { pasta, proximo: 1, ..Default::default() });
    if std::fs::create_dir_all(&a().pasta).is_err() {
        message_box(&tr("Não foi possível abrir o arquivo."), &tr("Notas Adesivas"), MB_OK | MB_ICONERROR);
        return;
    }
    let primeira_vez = !indice().exists();
    let Ok(linhas) = read_store(&indice(), true) else {
        message_box(&tr("Não foi possível abrir o arquivo."), &tr("Notas Adesivas"), MB_OK | MB_ICONERROR);
        return;
    };
    let notas: Vec<Nova> = linhas.iter().filter_map(|l| ler_linha(l)).collect();
    a().proximo = notas.iter().map(|n| n.id).max().unwrap_or(0) + 1;
    for n in notas {
        criar(n);
    }
    if a().notas.is_empty() {
        nova_nota(0);
        if primeira_vez {
            if let Some(n) = a().notas.first_mut() {
                let t = wz(&tr("Bem-vindo às Notas Adesivas!\r\n\r\nCtrl+N cria uma nota, Ctrl+1 a Ctrl+6 mudam a cor e um clique duplo na barra recolhe a nota."));
                enviar(n.edit, WM_SETTEXT, 0, t.as_ptr() as isize);
                n.suja = true;
            }
            salvar();
        }
    } else if novo {
        nova_nota(0);
    }
    if a().notas.is_empty() {
        std::process::exit(1);
    }
    unsafe {
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            if a().busca.as_ref().is_some_and(|b| IsDialogMessageW(b.dlg, &msg).as_bool()) {
                continue;
            }
            let alvo = a().notas.iter().find(|n| n.edit == msg.hwnd || n.h == msg.hwnd).map(|n| (n.h, n.edit));
            if let Some((h, edit)) = alvo {
                if msg.message == WM_KEYDOWN && key_down(VK_CONTROL.0) && !key_down(VK_MENU.0) {
                    let k = msg.wParam.0 as u16;
                    let shift = key_down(VK_SHIFT.0);
                    let cmd = match k {
                        0x38 if shift => Some(40),
                        0x37 if shift => Some(41),
                        x if x == 'T' as u16 => Some(7),
                        x if x == 'F' as u16 => Some(43),
                        x if x == 'N' as u16 => Some(10),
                        x if x == 'W' as u16 => Some(33),
                        x if x == 'Q' as u16 => Some(34),
                        x if x == 'M' as u16 => Some(32),
                        x if x == 'B' as u16 => Some(4),
                        x if x == 'I' as u16 => Some(5),
                        x if x == 'U' as u16 => Some(6),
                        0x31..=0x36 => Some(20 + (k - 0x31) as u32),
                        _ => None,
                    };
                    if let Some(c) = cmd {
                        comando(h, edit, c);
                        continue;
                    }
                    if k == VK_OEM_PLUS.0 || k == VK_ADD.0 {
                        mudar_tamanho(edit, 1);
                        marcar_suja(h);
                        continue;
                    }
                    if k == VK_OEM_MINUS.0 || k == VK_SUBTRACT.0 {
                        mudar_tamanho(edit, -1);
                        marcar_suja(h);
                        continue;
                    }
                }
            }
            if let Some((h, edit)) = alvo {
                if msg.message == WM_KEYDOWN && msg.wParam.0 as u16 == VK_TAB.0 && !key_down(VK_CONTROL.0) && extras::recuar(h, edit, key_down(VK_SHIFT.0)) {
                    continue;
                }
            }
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
    salvar();
}
