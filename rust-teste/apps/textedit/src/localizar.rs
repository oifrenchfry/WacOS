//! Buscar e Substituir como no TextEdit do Mac: uma faixa embaixo da barra com o campo de busca, ‹ ›, "Substituir" e OK.
//! Ctrl+F abre, Ctrl+H abre já com o campo de substituir, Ctrl+G / Ctrl+Shift+G vão à próxima / anterior, Ctrl+E busca a
//! seleção, Enter / Shift+Enter andam pelos resultados e Esc fecha. Maiúsculas e minúsculas contam como iguais.

use super::*;
use comum::windows::Win32::Graphics::Gdi::*;
use comum::windows::Win32::System::Diagnostics::Debug::MessageBeep;
use comum::windows::Win32::UI::Controls::{EM_REPLACESEL, EM_SCROLLCARET, EM_SETSEL};

const LINHA_H: f32 = 34.0;
const LINHA2_H: f32 = 30.0;
/// acima disto a contagem para (documentos enormes com uma letra na busca)
const MAX_CONTA: usize = 9999;

// ---- a busca num RichEdit, sem o estado da janela (testada abaixo)

fn msg(edit: HWND, m: u32, w_: usize, l: isize) -> isize {
    unsafe { SendMessageW(edit, m, WPARAM(w_), LPARAM(l)).0 }
}
fn selecao(edit: HWND) -> (i32, i32) {
    let mut c = CHARRANGE::default();
    msg(edit, EM_EXGETSEL, 0, &mut c as *mut _ as isize);
    (c.cpMin, c.cpMax)
}
fn selecionar(edit: HWND, de: i32, ate: i32) {
    let c = CHARRANGE { cpMin: de, cpMax: ate };
    msg(edit, EM_EXSETSEL, 0, &c as *const _ as isize);
}
/// o total de caracteres como o RichEdit conta (o fim de linha vale 1, não 2)
pub fn tamanho(edit: HWND) -> i32 {
    let g = GETTEXTLENGTHEX { flags: GETTEXTLENGTHEX_FLAGS(GTL_PRECISE.0 | GTL_NUMCHARS.0), codepage: 1200 };
    msg(edit, EM_GETTEXTLENGTHEX, &g as *const _ as usize, 0) as i32
}
/// a ocorrência seguinte a `de` (para trás: a anterior a `de`). `texto` e `novo` terminam em 0.
fn achar(edit: HWND, texto: &[u16], de: i32, frente: bool) -> Option<(i32, i32)> {
    if texto.len() <= 1 {
        return None;
    }
    let mut f = FINDTEXTEXW { chrg: CHARRANGE { cpMin: de, cpMax: if frente { -1 } else { 0 } }, lpstrText: PCWSTR(texto.as_ptr()), chrgText: CHARRANGE::default() };
    let r = msg(edit, EM_FINDTEXTEXW, frente as usize, &mut f as *mut _ as isize);
    let c = f.chrgText;
    (r >= 0).then_some((c.cpMin, c.cpMax))
}
/// seleciona a próxima (ou a anterior), dando a volta no fim do documento
pub fn seguinte(edit: HWND, texto: &[u16], frente: bool) -> bool {
    let (de, ate) = selecao(edit);
    let r = achar(edit, texto, if frente { ate } else { de }, frente).or_else(|| achar(edit, texto, if frente { 0 } else { tamanho(edit) }, frente));
    if let Some((x, y)) = r {
        selecionar(edit, x, y);
        msg(edit, EM_SCROLLCARET, 0, 0);
    }
    r.is_some()
}
pub fn contar(edit: HWND, texto: &[u16]) -> usize {
    let (mut de, mut n) = (0, 0);
    while let Some((_, fim)) = achar(edit, texto, de, true) {
        n += 1;
        if n >= MAX_CONTA || fim <= de {
            break;
        }
        de = fim;
    }
    n
}
/// troca a seleção, se ela for uma ocorrência, e vai à próxima
pub fn substituir(edit: HWND, texto: &[u16], novo: &[u16]) -> bool {
    let (de, ate) = selecao(edit);
    if ate > de && achar(edit, texto, de, true) == Some((de, ate)) {
        msg(edit, EM_REPLACESEL, 1, novo.as_ptr() as isize);
    }
    seguinte(edit, texto, true)
}
/// o documento do RichEdit (para um Ctrl+Z só desfazer a troca toda)
fn documento(edit: HWND) -> Option<ITextDocument> {
    let mut p: *mut std::ffi::c_void = std::ptr::null_mut();
    msg(edit, EM_GETOLEINTERFACE, 0, &mut p as *mut _ as isize);
    if p.is_null() {
        return None;
    }
    // o EM_GETOLEINTERFACE já conta a referência: o IUnknown a solta ao sair
    unsafe { IUnknown::from_raw(p) }.cast().ok()
}
pub fn substituir_tudo(edit: HWND, texto: &[u16], novo: &[u16]) -> usize {
    let doc = documento(edit);
    if let Some(d) = &doc {
        unsafe {
            let _ = d.BeginEditCollection();
        }
    }
    let largura = novo.len().saturating_sub(1) as i32;
    let (mut de, mut n) = (0, 0);
    while let Some((x, y)) = achar(edit, texto, de, true) {
        selecionar(edit, x, y);
        msg(edit, EM_REPLACESEL, 1, novo.as_ptr() as isize);
        de = x + largura;
        n += 1;
    }
    if let Some(d) = &doc {
        unsafe {
            let _ = d.EndEditCollection();
        }
    }
    n
}

// ---- a faixa

#[derive(Clone, Copy, PartialEq)]
enum Botao {
    Anterior,
    Proxima,
    Modo,
    Fechar,
    Substituir,
    Tudo,
}
#[derive(Default)]
pub struct Faixa {
    aberta: bool,
    substituindo: bool,
    campo: HWND,
    novo: HWND,
    achados: usize,
    botoes: Vec<(Botao, RectF)>,
    fonte: HFONT,
    pincel: HBRUSH,
    pincel_escuro: bool,
}

pub fn altura() -> f32 {
    let f = &a().faixa;
    if !f.aberta {
        0.0
    } else if f.substituindo {
        LINHA_H + LINHA2_H
    } else {
        LINHA_H
    }
}
/// o texto de um campo, terminado em 0
fn texto_de(h: HWND) -> Vec<u16> {
    unsafe {
        let n = GetWindowTextLengthW(h);
        let mut b = vec![0u16; n.max(0) as usize + 1];
        let n = GetWindowTextW(h, &mut b);
        b.truncate(n.max(0) as usize);
        b.push(0);
        b
    }
}
fn cria_campo() -> HWND {
    unsafe {
        let inst = GetModuleHandleW(None).unwrap_or_default();
        CreateWindowExW(WINDOW_EX_STYLE(0), w!("EDIT"), w!(""), WS_CHILD | WINDOW_STYLE(ES_AUTOHSCROLL as u32), 0, 0, 10, 10, wnd(), None, inst, None).unwrap_or_default()
    }
}
fn contar_agora() {
    let n = contar(a().edit, &texto_de(a().faixa.campo));
    a().faixa.achados = n;
    invalidate();
}
pub fn abrir(substituindo: bool) {
    if a().faixa.campo.0.is_null() {
        a().faixa.campo = cria_campo();
        a().faixa.novo = cria_campo();
    }
    let ja = a().faixa.aberta;
    a().faixa.aberta = true;
    a().faixa.substituindo = substituindo || (ja && a().faixa.substituindo);
    // a seleção de uma linha só vira o texto da busca
    if !ja {
        usar_selecao();
    }
    super::layout();
    unsafe {
        let _ = SetFocus(a().faixa.campo);
    }
    msg(a().faixa.campo, EM_SETSEL, 0, -1);
    contar_agora();
}
pub fn fechar() {
    if !a().faixa.aberta {
        return;
    }
    a().faixa.aberta = false;
    a().faixa.substituindo = false;
    a().faixa.botoes.clear();
    unsafe {
        let _ = ShowWindow(a().faixa.campo, SW_HIDE);
        let _ = ShowWindow(a().faixa.novo, SW_HIDE);
        let _ = SetFocus(a().edit);
    }
    super::layout();
}
/// Ctrl+E: a seleção (de uma linha) passa a ser o texto buscado
pub fn usar_selecao() {
    let (de, ate) = selecao(a().edit);
    if ate <= de || ate - de > 200 {
        return;
    }
    let mut b = vec![0u16; (ate - de) as usize * 2 + 2];
    let n = msg(a().edit, EM_GETSELTEXT, 0, b.as_mut_ptr() as isize).max(0) as usize;
    b.truncate(n);
    if b.iter().any(|&c| c == 13 || c == 10) {
        return;
    }
    b.push(0);
    if a().faixa.campo.0.is_null() {
        a().faixa.campo = cria_campo();
        a().faixa.novo = cria_campo();
    }
    unsafe {
        let _ = SetWindowTextW(a().faixa.campo, PCWSTR(b.as_ptr()));
    }
}
fn andar(frente: bool) {
    let t = texto_de(a().faixa.campo);
    if !seguinte(a().edit, &t, frente) && t.len() > 1 {
        unsafe {
            let _ = MessageBeep(MB_OK);
        }
    }
}
fn fazer(b: Botao) {
    match b {
        Botao::Anterior => andar(false),
        Botao::Proxima => andar(true),
        Botao::Modo => {
            a().faixa.substituindo = !a().faixa.substituindo;
            super::layout();
        }
        Botao::Fechar => fechar(),
        Botao::Substituir => {
            let (t, n) = (texto_de(a().faixa.campo), texto_de(a().faixa.novo));
            substituir(a().edit, &t, &n);
            contar_agora();
        }
        Botao::Tudo => {
            let (t, n) = (texto_de(a().faixa.campo), texto_de(a().faixa.novo));
            substituir_tudo(a().edit, &t, &n);
            contar_agora();
        }
    }
}
pub fn clique(x: f32, y: f32) -> bool {
    let Some(b) = a().faixa.botoes.iter().find(|b| in_rect(&b.1, x, y)).map(|b| b.0) else { return false };
    fazer(b);
    true
}
/// o texto da busca mudou (o campo avisa) ou o documento mudou
pub fn mudou(campo: HWND) {
    if !a().faixa.aberta {
        return;
    }
    if campo == a().faixa.campo {
        // busca enquanto digita: a partir do começo da seleção atual
        let t = texto_de(campo);
        let (de, _) = selecao(a().edit);
        if let Some((x, y)) = achar(a().edit, &t, de, true).or_else(|| achar(a().edit, &t, 0, true)) {
            selecionar(a().edit, x, y);
            msg(a().edit, EM_SCROLLCARET, 0, 0);
        }
        contar_agora();
    } else if campo == a().edit {
        contar_agora();
    }
}
/// os atalhos e as teclas dos campos; true = tratada
pub fn tecla(m: &MSG) -> bool {
    let k = m.wParam.0 as u16;
    let (ctrl, shift, alt) = (key_down(VK_CONTROL.0), key_down(VK_SHIFT.0), key_down(VK_MENU.0));
    // com Alt não: AltGr é Ctrl+Alt, e AltGr+E é o € em muitos teclados
    if ctrl && !alt {
        match k {
            0x46 => abrir(false),                     // F
            0x48 => abrir(true),                      // H
            0x47 if a().faixa.aberta => andar(!shift), // G
            0x47 => abrir(false),
            0x45 => {
                usar_selecao(); // E
                if a().faixa.aberta {
                    contar_agora();
                }
            }
            0x50 => imprimir::pedir(), // P
            _ => return false,
        }
        return true;
    }
    let (campo, novo) = (a().faixa.campo, a().faixa.novo);
    if !a().faixa.aberta {
        return false;
    }
    let nos_campos = m.hwnd == campo || m.hwnd == novo;
    match VIRTUAL_KEY(k) {
        VK_ESCAPE if nos_campos || m.hwnd == a().edit => fechar(),
        VK_RETURN if m.hwnd == campo => andar(!shift),
        VK_RETURN if m.hwnd == novo => fazer(Botao::Substituir),
        VK_TAB if nos_campos => unsafe {
            let _ = SetFocus(if m.hwnd == campo && a().faixa.substituindo { novo } else { campo });
        },
        _ => return false,
    }
    true
}
/// WM_CTLCOLOREDIT: os campos nas cores do tema
pub fn cor_do_campo(dc: HDC) -> LRESULT {
    let d = dark();
    unsafe {
        let (fundo, letra) = if d { (colorref(58, 58, 60), colorref(235, 235, 235)) } else { (colorref(255, 255, 255), colorref(20, 20, 20)) };
        SetTextColor(dc, letra);
        SetBkColor(dc, fundo);
        let f = &mut a().faixa;
        if f.pincel.is_invalid() || f.pincel_escuro != d {
            if !f.pincel.is_invalid() {
                let _ = DeleteObject(f.pincel);
            }
            f.pincel = CreateSolidBrush(fundo);
            f.pincel_escuro = d;
        }
        LRESULT(f.pincel.0 as isize)
    }
}
fn linha_campo(y: f32, largura: f32) -> RectF {
    rf(8.0, y + 5.0, (largura - 230.0).max(120.0), y + 29.0)
}
/// põe os dois campos do Windows dentro das molduras desenhadas (`topo` em pontos)
pub fn posicionar(topo: f32) {
    if !a().faixa.aberta {
        return;
    }
    unsafe {
        let mut r = RECT::default();
        let _ = GetClientRect(wnd(), &mut r);
        let s_ = sc();
        let largura = r.right as f32 / s_;
        let px = |v: f32| (v * s_).round() as i32;
        let alt = px(17.0);
        if !a().faixa.fonte.is_invalid() {
            let _ = DeleteObject(a().faixa.fonte);
        }
        let nome = wz("Segoe UI");
        a().faixa.fonte = CreateFontW(-px(12.5), 0, 0, 0, 400, 0, 0, 0, 1, 0, 0, 5, 0, pc(&nome));
        let c1 = linha_campo(topo, largura);
        let c2 = linha_campo(topo + LINHA_H - 4.0, largura);
        for (h, c, fim, visivel) in [(a().faixa.campo, c1, c1.right - 92.0, true), (a().faixa.novo, c2, c2.right - 6.0, a().faixa.substituindo)] {
            let _ = SendMessageW(h, WM_SETFONT, WPARAM(a().faixa.fonte.0 as usize), LPARAM(1));
            let _ = SetWindowPos(h, None, px(c.left + 24.0), px(c.top + 3.5), px(fim - c.left - 24.0).max(20), alt, SWP_NOZORDER | SWP_NOACTIVATE);
            let _ = ShowWindow(h, if visivel { SW_SHOWNA } else { SW_HIDE });
        }
    }
}
pub fn pintar(topo: f32) {
    a().faixa.botoes.clear();
    if !a().faixa.aberta {
        return;
    }
    let d = dark();
    let largura = app2d::size().width;
    let texto_c = if d { rgb(235, 235, 235, 1.0) } else { rgb(29, 29, 31, 1.0) };
    let cinza = if d { rgb(160, 160, 165, 1.0) } else { rgb(120, 120, 124, 1.0) };
    let sep = if d { rgb(255, 255, 255, 0.10) } else { rgb(0, 0, 0, 0.12) };
    let pilula = if d { rgb(255, 255, 255, 0.10) } else { rgb(0, 0, 0, 0.07) };
    let caixa = if d { rgb(58, 58, 60, 1.0) } else { rgb(255, 255, 255, 1.0) };
    fill(rf(0.0, topo, largura, topo + altura()), if d { rgb(44, 44, 46, 1.0) } else { rgb(246, 246, 246, 1.0) }, 0.0);
    fill(rf(0.0, topo + altura() - 0.75, largura, topo + altura()), sep, 0.0);
    let campo = |r: RectF, simbolo: &str| {
        fill(r, caixa, 6.0);
        stroke_rect(r, sep, 6.0, 0.75);
        text(simbolo, tf("icon"), rf(r.left + 2.0, r.top, r.left + 22.0, r.bottom), cinza);
    };
    let botao = |b: Botao, r: RectF, rotulo: &str, aceso: bool| {
        fill(r, if aceso { rgb(10, 132, 255, if d { 0.45 } else { 0.2 }) } else { pilula }, 6.0);
        text(rotulo, tf("ctl"), r, texto_c);
        a().faixa.botoes.push((b, r));
    };
    let c1 = linha_campo(topo, largura);
    campo(c1, "\u{E721}");
    if texto_de(a().faixa.campo).len() > 1 {
        let n = a().faixa.achados;
        let t = match n {
            0 => tr("Não encontrado"),
            1 => tr("1 encontrado"),
            _ => cf!(tr("%d encontrados"), n as i32),
        };
        text(&t, tf("conta"), rf(c1.right - 90.0, c1.top, c1.right - 8.0, c1.bottom), cinza);
    }
    let (y0, y1) = (c1.top, c1.bottom);
    let x = c1.right + 8.0;
    botao(Botao::Anterior, rf(x, y0, x + 26.0, y1), "‹", false);
    botao(Botao::Proxima, rf(x + 28.0, y0, x + 54.0, y1), "›", false);
    botao(Botao::Modo, rf(x + 60.0, y0, x + 158.0, y1), &tr("Substituir"), a().faixa.substituindo);
    botao(Botao::Fechar, rf(x + 164.0, y0, x + 216.0, y1), "OK", false);
    if a().faixa.substituindo {
        let c2 = linha_campo(topo + LINHA_H - 4.0, largura);
        campo(c2, "\u{E70F}");
        botao(Botao::Substituir, rf(x, c2.top, x + 104.0, c2.bottom), &tr("Substituir"), false);
        botao(Botao::Tudo, rf(x + 110.0, c2.top, x + 216.0, c2.bottom), &tr("Substituir Tudo"), false);
    }
}

#[cfg(test)]
pub(crate) mod testes {
    use super::*;

    /// um RichEdit escondido, sem a janela do TextEdit
    pub(crate) fn editor(texto: &str) -> HWND {
        unsafe {
            let _ = LoadLibraryW(w!("Msftedit.dll"));
            let inst = GetModuleHandleW(None).unwrap_or_default();
            let st = WS_POPUP | WINDOW_STYLE((ES_MULTILINE | ES_AUTOVSCROLL) as u32);
            let e = CreateWindowExW(WINDOW_EX_STYLE(0), MSFTEDIT_CLASS, w!(""), st, 0, 0, 400, 300, None, None, inst, None).expect("RichEdit");
            let _ = SendMessageW(e, EM_EXLIMITTEXT, WPARAM(0), LPARAM(0x7FFFFFFE));
            let t = wz(texto);
            let _ = SetWindowTextW(e, pc(&t));
            e
        }
    }
    fn lido(e: HWND) -> String {
        String::from_utf16_lossy(&texto_de(e)).trim_end_matches('\0').replace("\r\n", "\n").replace('\r', "\n")
    }

    #[test]
    fn busca_conta_e_substitui() {
        let e = editor("casa Casa\r\nasa casa");
        let t = wz("casa");
        assert_eq!(contar(e, &t), 3);
        assert_eq!(tamanho(e), 18);
        selecionar(e, 0, 0);
        assert!(seguinte(e, &t, true));
        assert_eq!(selecao(e), (0, 4));
        assert!(seguinte(e, &t, true));
        assert_eq!(selecao(e), (5, 9));
        assert!(seguinte(e, &t, false));
        assert_eq!(selecao(e), (0, 4));
        // para trás do começo dá a volta para a última
        assert!(seguinte(e, &t, false));
        assert_eq!(selecao(e), (14, 18));
        assert!(substituir(e, &t, &wz("lar")));
        assert_eq!(lido(e), "casa Casa\nasa lar");
        // a troca que contém o texto buscado não entra em laço
        assert_eq!(substituir_tudo(e, &t, &wz("casarão")), 2);
        assert_eq!(lido(e), "casarão casarão\nasa lar");
        assert_eq!(contar(e, &wz("")), 0);
        assert!(!seguinte(e, &wz("zzz"), true));
    }
}
