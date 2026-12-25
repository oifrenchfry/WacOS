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
    /// as cópias deste documento: ficam enquanto ele estiver aberto, para o Ctrl+Z voltar a elas
    copias: Vec<String>,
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

/// a cópia na tela (None = o arquivo do disco), para o desfazer
pub fn copia() -> Option<String> {
    ed().copia.clone()
}

/// uma cópia temporária que some junto com as outras quando o documento fecha
pub fn guardar_copia(c: String) {
    ed().copias.push(c);
}

/// volta a uma cópia guardada
pub fn usar_copia(c: Option<String>) {
    if let Some(x) = &c {
        if !ed().copias.contains(x) {
            ed().copias.push(x.clone());
        }
    }
    if c != ed().copia {
        recarregar(c);
    }
}

/// ao abrir outro documento ou fechar: esquece o anterior e apaga as cópias dele
pub fn novo_documento() {
    fechar_caixa();
    ed().copia = None;
    for c in ed().copias.drain(..) {
        let _ = std::fs::remove_file(c);
    }
    SENHA.lock().unwrap_or_else(|e| e.into_inner()).clear();
    ed().campos.clear();
    ed().pedindo_senha = false;
}

/// manda o desenhista reabrir (a cópia, ou o original) sem perder a rolagem
pub fn recarregar(copia: Option<String>) {
    ed().copia = copia;
    ed().campos.clear();
    let a = a();
    a.gen += 1;
    a.pages.clear();
    a.error.clear();
    a.marcados.clear();
    busca::novo_documento();
    render::abrir(arquivo(), a.gen);
    doc::set_title();
    invalidate();
}

/// aplica `f` ao documento da tela e mostra o resultado (um passo do desfazer)
pub fn mudar(f: impl FnOnce(&mut lopdf::Document) -> std::result::Result<(), paginas::Erro>) -> bool {
    let r = paginas::abrir(std::path::Path::new(&arquivo())).and_then(|mut d| {
        f(&mut d)?;
        ed().n += 1;
        let c = sistema::temporario(&format!("paginas-{}.pdf", ed().n));
        d.save(&c).map_err(|x| x.to_string())?;
        Ok(c.to_string_lossy().into_owned())
    });
    match r {
        Ok(c) => {
            doc::lembrar();
            ed().copias.push(c.clone());
            recarregar(Some(c));
            true
        }
        Err(x) => {
            let msg = if x == "cifrado" || !senha().is_empty() { "PDFs com senha podem ser vistos, mas não alterados." } else { "Não foi possível alterar o PDF." };
            message_box(&tr(msg), &tr("Pré-Visualização"), MB_OK | MB_ICONINFORMATION);
            false
        }
    }
}

/// o documento terminou de abrir: os campos do formulário, o sumário e as notas, ou o pedido de senha
pub fn chegou(erro: &str) {
    ed().campos.clear();
    lateral::ler_estrutura();
    if erro == tr("O PDF tem senha.") {
        pedir_senha();
    } else if erro.is_empty() && senha().is_empty() {
        if let Ok(d) = paginas::abrir(std::path::Path::new(&arquivo())) {
            ed().campos = paginas::campos(&d);
        }
    }
}

// ------------------------------------------------------------------ páginas

/// as marcas ainda não salvas acompanham as páginas (`para(p)` = o lugar novo; None = saiu)
pub fn remapear(para: impl Fn(usize) -> Option<usize>) {
    a().sel = None;
    let anns = std::mem::take(&mut a().anns);
    a().anns = anns
        .into_iter()
        .filter_map(|mut an| {
            an.page = para(an.page.max(0) as usize)? as i32;
            Some(an)
        })
        .collect();
}

/// as miniaturas escolhidas, ou a página atual
pub fn paginas_escolhidas() -> Vec<usize> {
    if a().marcados.is_empty() {
        vec![current_page()]
    } else {
        a().marcados.iter().copied().filter(|&i| i < a().pages.len()).collect()
    }
}

pub fn girar_paginas(quais: &[usize], graus: i64) {
    let marcados = a().marcados.clone();
    // as marcas ainda não salvas não giram com a página: pede para salvar antes
    if a().anns.iter().any(|an| quais.contains(&(an.page.max(0) as usize))) {
        doc::salvar();
        if doc::sujo() {
            return;
        }
    }
    if mudar(|d| quais.iter().try_for_each(|&i| paginas::girar(d, i, graus))) {
        a().marcados = marcados;
    }
}

pub fn apagar_paginas(quais: &[usize]) {
    let n = a().pages.len();
    let mut v: Vec<usize> = quais.iter().copied().filter(|&i| i < n).collect();
    v.sort_unstable();
    v.dedup();
    if v.is_empty() || v.len() >= n {
        return;
    }
    if mudar(|d| v.iter().rev().try_for_each(|&i| paginas::apagar(d, i))) {
        remapear(|p| (!v.contains(&p)).then(|| p - v.iter().filter(|&&i| i < p).count()));
    }
}

/// junta arquivos (PDFs inteiros, imagens como uma página cada) antes da página `em`
pub fn inserir_arquivos(arquivos: &[String], em: usize) {
    let mut entraram = 0;
    let mut falharam = 0;
    let ok = mudar(|d| {
        for arq in arquivos {
            let outro = if sistema::is_pdf(arq) {
                paginas::abrir(std::path::Path::new(arq)).ok()
            } else {
                sistema::ler_imagem(arq).and_then(|img| {
                    let mut n = pdfx::novo();
                    let (w, h) = (img.w as f32 * 0.75, img.h as f32 * 0.75);
                    let feito = if img.opaca() {
                        let j = sistema::codificar(&img, sistema::Formato::Jpeg, 0.9, None)?;
                        pdfx::pagina_de_imagem(&mut n, pdfx::Dados::Jpeg(&j, false), img.w, img.h, w, h)
                    } else {
                        pdfx::pagina_de_imagem(&mut n, pdfx::Dados::Bgra(&img.px), img.w, img.h, w, h)
                    };
                    feito.ok().map(|_| n)
                })
            };
            match outro.and_then(|o| paginas::inserir(d, em + entraram, o).ok()) {
                Some(k) => entraram += k,
                None => falharam += 1,
            }
        }
        if entraram == 0 {
            return Err("nada".into());
        }
        Ok(())
    });
    if ok {
        remapear(|p| Some(if p >= em { p + entraram } else { p }));
        a().marcados = (em..em + entraram).collect();
    }
    if ok && falharam > 0 {
        message_box(&cf!(tr("%d arquivos não puderam ser juntados."), falharam), &tr("Pré-Visualização"), MB_OK | MB_ICONINFORMATION);
    }
}

pub fn menu_pagina(i: usize, x: i32, y: i32) {
    commit();
    let mut p = POINT { x, y };
    unsafe {
        let _ = ClientToScreen(a().hwnd, &mut p);
    }
    let n = a().pages.len();
    let quais: Vec<usize> = if a().marcados.contains(&i) { a().marcados.iter().copied().collect() } else { vec![i] };
    let varias = quais.len() > 1;
    let itens = [
        ctxmenu::Item::new(tr("Girar à Esquerda"), 1),
        ctxmenu::Item::new(tr("Girar à Direita"), 2),
        ctxmenu::Item::sep(),
        ctxmenu::Item::new(tr("Mover para Cima"), 3).disabled(i == 0 || varias),
        ctxmenu::Item::new(tr("Mover para Baixo"), 4).disabled(i + 1 >= n || varias),
        ctxmenu::Item::new(tr("Inserir Páginas de Arquivo…"), 5),
        ctxmenu::Item::new(tr(if varias { "Apagar Páginas" } else { "Apagar Página" }), 6).disabled(quais.len() >= n),
        ctxmenu::Item::new(tr("Exportar…"), 8),
        ctxmenu::Item::sep(),
        ctxmenu::Item::new(tr("Salvar"), 7).shortcut("Ctrl+S").disabled(!doc::sujo()),
    ];
    match ctxmenu::show_items(a().hwnd, p, &itens) {
        1 => girar_paginas(&quais, -90),
        2 => girar_paginas(&quais, 90),
        3 => mover(i, i - 1),
        4 => mover(i, i + 1),
        5 => inserir(i + 1),
        6 => apagar_paginas(&quais),
        7 => doc::salvar(),
        8 => painel::exportar(),
        _ => {}
    }
}

fn mover(de: usize, para: usize) {
    if mudar(|d| paginas::mover(d, de, para)) {
        remapear(|p| {
            Some(if p == de {
                para
            } else if p == para {
                de
            } else {
                p
            })
        });
    }
}

pub fn inserir(em: usize) {
    let v = sistema::escolher_varios();
    if !v.is_empty() {
        inserir_arquivos(&v, em);
    }
}

// ------------------------------------------------------------------ formulário

/// o retângulo do campo na tela (DIPs)
fn na_tela(c: &Campo) -> Option<RectF> {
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
        if m == WM_KEYDOWN && !ed().pedindo_senha && marca::atalho_da_janela(w_.0 as u16) {
            commit();
            let _ = PostMessageW(a().hwnd, WM_KEYDOWN, w_, l);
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
    recarregar(None);
}
