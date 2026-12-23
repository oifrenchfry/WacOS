//! O PDF na Pré-Visualização: botão direito na miniatura para girar, mover, apagar e juntar páginas; clique num
//! campo para preencher o formulário; PDF com senha pede a senha. As mudanças ficam numa cópia temporária, que é o
//! que se vê; Ctrl+S grava por cima do original. O que mexe no arquivo está em paginas.rs.

use std::sync::Mutex;

use super::*;
use comum::ctxmenu;
use paginas::{Campo, Tipo};

pub const WM_PV_CAMPO: u32 = WM_APP + 11;
pub const WM_PV_SENHA: u32 = WM_APP + 12;

/// a senha do PDF aberto (a thread que desenha, a que lê o texto e a impressão usam)
static SENHA: Mutex<String> = Mutex::new(String::new());

pub fn senha() -> String {
    SENHA.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

#[derive(Default)]
struct Ed {
    /// a cópia com as mudanças (None = o arquivo como está no disco)
    copia: Option<String>,
    n: u32,
    campos: Vec<Campo>,
    /// a caixa de texto aberta sobre um campo (ou a da senha)
    caixa: HWND,
    antigo: isize,
    fonte: HFONT,
    campo: Option<usize>,
    pedindo_senha: bool,
}
static E: Global<Option<Ed>> = Global::new(None);
fn ed() -> &'static mut Ed {
    E.get().get_or_insert_with(Ed::default)
}

/// o arquivo que está na tela
pub fn arquivo() -> String {
    ed().copia.clone().unwrap_or_else(|| a().path.clone())
}

pub fn alterado() -> bool {
    ed().copia.is_some()
}

fn apagar_copia() {
    if let Some(c) = ed().copia.take() {
        let _ = std::fs::remove_file(c);
    }
}

/// antes de abrir outro documento: oferece salvar e esquece o anterior.
/// false = não deu para salvar; fica no documento atual, que as alterações só existem na cópia
pub fn novo_documento() -> bool {
    fechar_caixa();
    if alterado() {
        let r = message_box(&tr("Salvar as alterações no PDF?"), &tr("Pré-Visualização"), MB_YESNO | MB_ICONWARNING);
        if r == IDYES && !salvar() {
            return false;
        }
        apagar_copia();
    }
    SENHA.lock().unwrap_or_else(|e| e.into_inner()).clear();
    ed().campos.clear();
    ed().pedindo_senha = false;
    true
}

/// ao fechar a janela: false = o usuário desistiu de fechar
pub fn pode_fechar() -> bool {
    commit();
    if !alterado() {
        return true;
    }
    let r = message_box(&tr("Salvar as alterações no PDF?"), &tr("Pré-Visualização"), MB_YESNOCANCEL | MB_ICONWARNING);
    if r == IDCANCEL || (r == IDYES && !salvar()) {
        return false;
    }
    apagar_copia();
    true
}

/// ao sair da conta ou desligar: pergunta como no fechar, mas não apaga a cópia (o desligamento pode ser cancelado)
pub fn pode_desligar() -> bool {
    commit();
    if !alterado() {
        return true;
    }
    let r = message_box(&tr("Salvar as alterações no PDF?"), &tr("Pré-Visualização"), MB_YESNOCANCEL | MB_ICONWARNING);
    r != IDCANCEL && (r != IDYES || salvar())
}

pub fn salvar() -> bool {
    commit();
    let Some(c) = ed().copia.clone() else { return true };
    let alvo = a().path.clone();
    let tmp = format!("{alvo}.tmp");
    // o desenhista abre o arquivo por pouco tempo: algumas tentativas bastam
    let ok = std::fs::copy(&c, &tmp).is_ok() && (0..20).any(|_| std::fs::rename(&tmp, &alvo).is_ok() || { std::thread::sleep(std::time::Duration::from_millis(50)); false });
    if ok {
        recarregar_de(None);
    } else {
        let _ = std::fs::remove_file(&tmp);
        message_box(&tr("Não foi possível salvar o PDF."), &tr("Pré-Visualização"), MB_OK | MB_ICONERROR);
    }
    ok
}

/// manda o desenhista reabrir (a cópia nova, ou o original) sem perder a rolagem
fn recarregar_de(copia: Option<String>) {
    let velha = std::mem::replace(&mut ed().copia, copia);
    let a = a();
    a.gen += 1;
    a.pages.clear();
    a.error.clear();
    busca::novo_documento();
    let (m, cv) = fila();
    let mut f = m.lock().unwrap();
    f.jobs.clear();
    f.path = arquivo();
    f.gen = a.gen;
    cv.notify_one();
    drop(f);
    if let Some(v) = velha {
        let _ = std::fs::remove_file(v);
    }
    set_title();
    invalidate();
}

/// aplica `f` ao documento da tela e mostra o resultado
fn mudar(f: impl FnOnce(&mut lopdf::Document) -> std::result::Result<(), paginas::Erro>) -> bool {
    let r = paginas::abrir(std::path::Path::new(&arquivo())).and_then(|mut d| {
        f(&mut d)?;
        ed().n += 1;
        let c = std::env::temp_dir().join(format!("wacos-preview-{}-{}.pdf", std::process::id(), ed().n));
        d.save(&c).map_err(|x| x.to_string())?;
        Ok(c.to_string_lossy().into_owned())
    });
    match r {
        Ok(c) => {
            recarregar_de(Some(c));
            true
        }
        Err(x) => {
            let msg = if x == "cifrado" || !senha().is_empty() { "PDFs com senha podem ser vistos, mas não alterados." } else { "Não foi possível alterar o PDF." };
            message_box(&tr(msg), &tr("Pré-Visualização"), MB_OK | MB_ICONINFORMATION);
            false
        }
    }
}

/// o documento terminou de abrir: os campos do formulário, ou o pedido de senha
pub fn chegou(erro: &str) {
    ed().campos.clear();
    if erro == tr("O PDF tem senha.") {
        pedir_senha();
    } else if erro.is_empty() && senha().is_empty() {
        if let Ok(d) = paginas::abrir(std::path::Path::new(&arquivo())) {
            ed().campos = paginas::campos(&d);
        }
    }
}

// ------------------------------------------------------------------ páginas

pub fn menu_pagina(i: usize, x: i32, y: i32) {
    commit();
    let mut p = POINT { x, y };
    unsafe {
        let _ = ClientToScreen(a().hwnd, &mut p);
    }
    let n = a().pages.len();
    let itens = [
        ctxmenu::Item::new(tr("Girar à Esquerda"), 1),
        ctxmenu::Item::new(tr("Girar à Direita"), 2),
        ctxmenu::Item::sep(),
        ctxmenu::Item::new(tr("Mover para Cima"), 3).disabled(i == 0),
        ctxmenu::Item::new(tr("Mover para Baixo"), 4).disabled(i + 1 >= n),
        ctxmenu::Item::new(tr("Inserir Páginas de Arquivo…"), 5),
        ctxmenu::Item::new(tr("Apagar Página"), 6).disabled(n < 2),
        ctxmenu::Item::sep(),
        ctxmenu::Item::new(tr("Salvar"), 7).shortcut("Ctrl+S").disabled(!alterado()),
    ];
    match ctxmenu::show_items(a().hwnd, p, &itens) {
        1 => {
            mudar(|d| paginas::girar(d, i, -90));
        }
        2 => {
            mudar(|d| paginas::girar(d, i, 90));
        }
        3 => mover(i, i - 1),
        4 => mover(i, i + 1),
        5 => inserir(i + 1),
        6 => {
            if mudar(|d| paginas::apagar(d, i)) {
                a().anns.retain(|an| an.page != i as i32);
                for an in a().anns.iter_mut().filter(|an| an.page > i as i32) {
                    an.page -= 1;
                }
            }
        }
        7 => {
            salvar();
        }
        _ => {}
    }
}

fn mover(de: usize, para: usize) {
    if mudar(|d| paginas::mover(d, de, para)) {
        for an in a().anns.iter_mut() {
            if an.page == de as i32 {
                an.page = para as i32;
            } else if an.page == para as i32 {
                an.page = de as i32;
            }
        }
    }
}

fn inserir(em: usize) {
    let (p, t) = (tr("Documentos PDF"), tr("Todos"));
    let Some(arq) = pick_file(false, &[(&p, "*.pdf"), (&t, "*.*")], None, None) else { return };
    let mut entraram = 0;
    if mudar(|d| {
        let outro = paginas::abrir(std::path::Path::new(&arq))?;
        entraram = paginas::inserir(d, em, outro)?;
        Ok(())
    }) {
        for an in a().anns.iter_mut().filter(|an| an.page >= em as i32) {
            an.page += entraram as i32;
        }
    }
}

// ------------------------------------------------------------------ formulário

/// o retângulo do campo na tela (DIPs)
fn na_tela(c: &Campo) -> Option<RectF> {
    if a().rot != 0 {
        return None;
    }
    let r = page_rect(c.pagina as i32)?;
    let (w, h) = (r.right - r.left, r.bottom - r.top);
    Some(rf(r.left + c.area[0] * w, r.top + c.area[1] * h, r.left + c.area[2] * w, r.top + c.area[3] * h))
}

/// os campos em azul claro, como o Mac mostra onde dá para escrever
pub unsafe fn pintar(rt: &ID2D1RenderTarget, br: &ID2D1SolidColorBrush) {
    for c in &ed().campos {
        let Some(r) = na_tela(c) else { continue };
        br.SetColor(&col(0.0, 0.48, 1.0, 0.10));
        rt.FillRectangle(&r, br);
        br.SetColor(&col(0.0, 0.48, 1.0, 0.35));
        rt.DrawRectangle(&r, br, 1.0, None);
    }
}

fn campo_em(x: f32, y: f32) -> Option<usize> {
    if y <= a().tb || x < side_w() {
        return None;
    }
    ed().campos.iter().position(|c| na_tela(c).is_some_and(|r| hit(&r, x, y)))
}

pub fn sobre_campo(x: f32, y: f32) -> bool {
    campo_em(x, y).is_some()
}

/// clique num campo: devolve true se era um
pub fn clique(x: f32, y: f32) -> bool {
    let Some(i) = campo_em(x, y) else {
        commit();
        return false;
    };
    commit();
    // gravar o anterior relê os campos: este pode ter saído do lugar
    let Some(c) = ed().campos.get(i).cloned() else { return true };
    match &c.tipo {
        Tipo::Marca { .. } => {
            mudar(|d| paginas::marcar(d, &c));
        }
        Tipo::Lista(opcoes) => {
            let mut p = POINT { x: (x * sc()) as i32, y: (y * sc()) as i32 };
            unsafe {
                let _ = ClientToScreen(a().hwnd, &mut p);
            }
            let itens: Vec<ctxmenu::Item> = opcoes.iter().enumerate().map(|(k, o)| ctxmenu::Item::new(o.clone(), k as i32 + 1).checked(*o == c.valor)).collect();
            let k = ctxmenu::show_items(a().hwnd, p, &itens);
            if let Some(v) = (k > 0).then(|| opcoes.get(k as usize - 1)).flatten() {
                mudar(|d| paginas::preencher(d, &c, v));
            }
        }
        Tipo::Texto { multilinha } => {
            let Some(r) = na_tela(&c) else { return true };
            ed().campo = Some(i);
            let estilo = if *multilinha { ES_MULTILINE | ES_AUTOVSCROLL | ES_WANTRETURN } else { ES_AUTOHSCROLL };
            let altura = if *multilinha { 13.0 * zoom() } else { ((r.bottom - r.top) * 0.66).clamp(9.0, 40.0) };
            abrir_caixa(r, altura, estilo as u32, &c.valor.replace('\n', "\r\n"));
        }
    }
    true
}

fn abrir_caixa(r: RectF, letra: f32, estilo: u32, valor: &str) {
    let s = sc();
    unsafe {
        let e = ed();
        if !e.fonte.is_invalid() {
            let _ = DeleteObject(e.fonte);
        }
        e.fonte = CreateFontW(-((letra * s).round() as i32), 0, 0, 0, FW_NORMAL.0 as i32, 0, 0, 0, DEFAULT_CHARSET.0 as u32, 0, 0, CLEARTYPE_QUALITY.0 as u32, 0, w!("Arial"));
        let hi: HINSTANCE = GetModuleHandleW(None).unwrap_or_default().into();
        let t = wz(valor);
        let Ok(h) = CreateWindowExW(
            WINDOW_EX_STYLE(0),
            w!("EDIT"),
            pc(&t),
            WS_CHILD | WS_VISIBLE | WS_BORDER | WINDOW_STYLE(estilo),
            (r.left * s) as i32,
            (r.top * s) as i32,
            ((r.right - r.left) * s) as i32,
            ((r.bottom - r.top) * s) as i32,
            a().hwnd,
            None,
            hi,
            None,
        ) else {
            return;
        };
        SendMessageW(h, WM_SETFONT, WPARAM(e.fonte.0 as usize), LPARAM(1));
        e.antigo = SetWindowLongPtrW(h, GWLP_WNDPROC, caixa_proc as *const () as isize);
        e.caixa = h;
        SendMessageW(h, 0x00B1, WPARAM(0), LPARAM(-1)); // EM_SETSEL
        let _ = SetFocus(h);
    }
}

extern "system" fn caixa_proc(h: HWND, m: u32, w_: WPARAM, l: LPARAM) -> LRESULT {
    unsafe {
        let multi = GetWindowLongW(h, GWL_STYLE) as u32 & ES_MULTILINE as u32 != 0;
        if m == WM_KEYDOWN && w_.0 as u16 == VK_ESCAPE.0 {
            let _ = PostMessageW(a().hwnd, WM_PV_CAMPO, WPARAM(0), LPARAM(0));
            return LRESULT(0);
        }
        if m == WM_KEYDOWN && w_.0 as u16 == VK_RETURN.0 && !multi {
            let msg = if ed().pedindo_senha { WM_PV_SENHA } else { WM_PV_CAMPO };
            let _ = PostMessageW(a().hwnd, msg, WPARAM(1), LPARAM(0));
            return LRESULT(0);
        }
        if m == WM_CHAR && (w_.0 == 27 || (w_.0 == 13 && !multi)) {
            return LRESULT(0);
        }
        // sair do campo grava (a caixa da senha continua)
        if m == WM_KILLFOCUS && !ed().pedindo_senha {
            let _ = PostMessageW(a().hwnd, WM_PV_CAMPO, WPARAM(1), LPARAM(h.0 as isize));
        }
        let old: WNDPROC = std::mem::transmute(ed().antigo);
        CallWindowProcW(old, h, m, w_, l)
    }
}

fn texto_da_caixa() -> String {
    unsafe {
        let n = GetWindowTextLengthW(ed().caixa);
        let mut b = vec![0u16; n as usize + 1];
        let k = GetWindowTextW(ed().caixa, &mut b);
        from_w(&b[..k as usize])
    }
}

fn fechar_caixa() {
    let h = std::mem::take(&mut ed().caixa);
    ed().campo = None;
    if !h.0.is_null() {
        unsafe {
            let _ = DestroyWindow(h);
        }
    }
}

/// grava o que está na caixa do campo (se mudou)
pub fn commit() {
    if ed().caixa.0.is_null() || ed().pedindo_senha {
        return;
    }
    let t = texto_da_caixa().replace("\r\n", "\n");
    let c = ed().campo.and_then(|i| ed().campos.get(i).cloned());
    fechar_caixa();
    if let Some(c) = c.filter(|c| c.valor != t) {
        mudar(|d| paginas::preencher(d, &c, &t));
    }
}

/// WM_PV_CAMPO: wparam 1 grava, 0 desiste; lparam = a caixa que perdeu o foco (0 = tecla)
pub fn mensagem_campo(gravar: bool, caixa: isize) {
    if caixa != 0 && ed().caixa.0 as isize != caixa {
        return; // era de uma caixa que já fechou
    }
    if gravar {
        commit();
    } else if ed().pedindo_senha {
        ed().pedindo_senha = false;
        fechar_caixa();
    } else {
        fechar_caixa();
    }
}

// ------------------------------------------------------------------ senha

fn pedir_senha() {
    fechar_caixa();
    let errada = !senha().is_empty();
    ed().pedindo_senha = true;
    a().error = tr(if errada { "Senha incorreta. Digite de novo e aperte Enter." } else { "Este PDF tem senha. Digite e aperte Enter." });
    let (w, h) = view_size();
    let (cx, cy) = (side_w() + w / 2.0, a().tb + h / 2.0);
    abrir_caixa(rf(cx - 130.0, cy + 24.0, cx + 130.0, cy + 50.0), 14.0, (ES_AUTOHSCROLL | ES_PASSWORD) as u32, "");
}

pub fn mensagem_senha() {
    if !ed().pedindo_senha {
        return;
    }
    let s = texto_da_caixa();
    if s.is_empty() {
        return;
    }
    ed().pedindo_senha = false;
    fechar_caixa();
    *SENHA.lock().unwrap_or_else(|e| e.into_inner()) = s;
    recarregar_de(None);
}
