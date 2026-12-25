//! Os comandos (menu "...", barra de menus, atalhos) e o que eles fazem.

use comum::ctxmenu::{self, Item};

use super::*;

pub const C_ABRIR: i32 = 1;
pub const C_NOVO_AREA: i32 = 2;
pub const C_SALVAR: i32 = 3;
pub const C_EXPORTAR: i32 = 4;
pub const C_IMPRIMIR: i32 = 5;
pub const C_VERSOES: i32 = 6;
pub const C_FECHAR: i32 = 7;
pub const C_DESFAZER: i32 = 10;
pub const C_REFAZER: i32 = 11;
pub const C_CORTAR: i32 = 12;
pub const C_COPIAR: i32 = 13;
pub const C_COLAR: i32 = 14;
pub const C_SEL_TUDO: i32 = 15;
pub const C_APAGAR: i32 = 16;
pub const C_BUSCAR: i32 = 17;
pub const C_COPIAR_PAGINA: i32 = 18;
pub const C_MARCAR: i32 = 20;
pub const C_DESTACAR: i32 = 21;
pub const C_SUBLINHAR: i32 = 22;
pub const C_RISCAR: i32 = 23;
pub const C_ROT_E: i32 = 24;
pub const C_ROT_D: i32 = 25;
pub const C_ESPELHAR_H: i32 = 26;
pub const C_ESPELHAR_V: i32 = 27;
pub const C_RECORTAR: i32 = 28;
pub const C_TAMANHO: i32 = 29;
pub const C_COR: i32 = 30;
pub const C_FUNDO: i32 = 31;
pub const C_ASSUNTO: i32 = 32;
pub const C_INSERIR: i32 = 33;
pub const C_OCR: i32 = 34;
pub const C_ZOOM_MAIS: i32 = 40;
pub const C_ZOOM_MENOS: i32 = 41;
pub const C_AJUSTAR: i32 = 42;
pub const C_REAL: i32 = 43;
pub const C_APRESENTAR: i32 = 44;
pub const C_TELA: i32 = 45;
pub const C_LUPA: i32 = 46;
pub const C_INFO: i32 = 47;
pub const C_IR: i32 = 48;
pub const C_VOLTAR: i32 = 49;
pub const C_AVANCAR: i32 = 50;
pub const C_MARCADOR: i32 = 51;
pub const C_AJUSTES: i32 = 52;
/// C_LATERAL + modo de lateral::
pub const C_LATERAL: i32 = 60;
/// C_VISTA + 0 rolagem contínua, 1 uma página, 2 duas páginas
pub const C_VISTA: i32 = 70;

pub fn comando(c: i32) {
    if !matches!(c, C_ZOOM_MAIS | C_ZOOM_MENOS | C_AJUSTAR | C_REAL) {
        doc::commit_edicoes();
    }
    let aberto = !a().pages.is_empty();
    // sem documento só dá para abrir, colar, ajustar e fechar
    if !aberto && !matches!(c, C_ABRIR | C_NOVO_AREA | C_COLAR | C_FECHAR | C_AJUSTES) {
        return;
    }
    match c {
        C_ABRIR => open_dialog(),
        C_NOVO_AREA => doc::novo_da_area(),
        C_SALVAR => doc::salvar(),
        C_EXPORTAR => painel::exportar(),
        C_IMPRIMIR => imprimir(),
        C_VERSOES => menu_versoes(),
        C_FECHAR => unsafe {
            let _ = PostMessageW(a().hwnd, WM_CLOSE, WPARAM(0), LPARAM(0));
        },
        C_DESFAZER => doc::desfazer(),
        C_REFAZER => doc::refazer(),
        C_CORTAR => copiar(true),
        C_COPIAR => copiar(false),
        C_COLAR => colar(),
        C_SEL_TUDO => selecionar_tudo(),
        C_APAGAR => apagar(),
        C_BUSCAR => busca::abrir(),
        C_COPIAR_PAGINA => copiar_pagina(),
        C_MARCAR => set_markup(!a().markup),
        C_DESTACAR => {
            marca::destacar(T_DEST);
        }
        C_SUBLINHAR => {
            marca::destacar(T_UNDER);
        }
        C_RISCAR => {
            marca::destacar(T_STRIKE);
        }
        C_ROT_E => doc::girar(3),
        C_ROT_D => doc::girar(1),
        C_ESPELHAR_H => doc::espelhar(true),
        C_ESPELHAR_V => doc::espelhar(false),
        C_RECORTAR => {
            if a().selecao.is_some() {
                recortar();
            } else {
                // sem área escolhida: abre a ferramenta de recorte
                set_markup(true);
                a().tool = T_CROP;
                invalidate();
            }
        }
        C_TAMANHO => painel::tamanho(),
        C_COR => painel::cores(),
        C_FUNDO => doc::remover_fundo(),
        C_ASSUNTO => doc::copiar_assunto(),
        C_INSERIR if a().pdf => edicao::inserir(current_page() + 1),
        C_OCR => detectar_texto(),
        C_ZOOM_MAIS => set_zoom(zoom() * 1.25, None),
        C_ZOOM_MENOS => set_zoom(zoom() / 1.25, None),
        C_AJUSTAR => ajustar_a_janela(),
        C_REAL => set_zoom(1.0, None),
        C_APRESENTAR => apresentar(!a().apresentando),
        C_TELA => {
            let cheia = a().tela_cheia.is_some();
            tela_cheia(!cheia);
        }
        C_LUPA => {
            a().lupa = !a().lupa;
            invalidate();
        }
        C_INFO => painel::informacoes(),
        C_IR => painel::ir_para(),
        C_VOLTAR => voltar(),
        C_AVANCAR => avancar(),
        C_MARCADOR => lateral::alternar_marcador(),
        C_AJUSTES => painel::ajustes(),
        c if (C_LATERAL..C_LATERAL + 6).contains(&c) => lateral::mudar_modo(c - C_LATERAL),
        c if (C_VISTA..C_VISTA + 3).contains(&c) => set_vista(c - C_VISTA),
        _ => {}
    }
}

pub fn ajustar_a_janela() {
    a().fit = true;
    a().sx = 0.0;
    a().sy = 0.0;
    clamp_scroll();
    invalidate();
}

fn item(t: &str, c: i32, atalho: &str) -> Item {
    let i = Item::new(tr(t), c);
    if atalho.is_empty() {
        i
    } else {
        i.shortcut(atalho)
    }
}

fn mostrar_menu(itens: &[Item], x: f32, y: f32) -> i32 {
    let s = sc();
    let mut p = POINT { x: (x * s) as i32, y: (y * s) as i32 };
    unsafe {
        let _ = ClientToScreen(a().hwnd, &mut p);
    }
    ctxmenu::show_items(a().hwnd, p, itens)
}

/// o menu "..." da barra: tudo o que a Pré-Visualização faz
pub fn menu_principal(r: RectF) {
    let pdf = a().pdf;
    let img = !pdf;
    let vazio = a().pages.is_empty();
    let sel_texto = busca::selecionado();
    let arquivo = vec![
        item("Abrir…", C_ABRIR, "Ctrl+O"),
        item("Novo da Área de Transferência", C_NOVO_AREA, "Ctrl+N"),
        Item::sep(),
        item("Salvar", C_SALVAR, "Ctrl+S").disabled(vazio),
        item("Exportar…", C_EXPORTAR, "Ctrl+Shift+S").disabled(vazio),
        item("Versões Anteriores…", C_VERSOES, "Ctrl+Alt+Z").disabled(a().path.is_empty() || doc::versoes(&a().path).is_empty()),
        Item::sep(),
        item("Imprimir…", C_IMPRIMIR, "Ctrl+P").disabled(vazio),
    ];
    let editar = vec![
        item("Desfazer", C_DESFAZER, "Ctrl+Z").disabled(!doc::pode_desfazer()),
        item("Refazer", C_REFAZER, "Ctrl+Shift+Z").disabled(!doc::pode_refazer()),
        Item::sep(),
        item("Recortar para a Área de Transferência", C_CORTAR, "Ctrl+X").disabled(vazio || pdf),
        item("Copiar", C_COPIAR, "Ctrl+C").disabled(vazio),
        item("Colar", C_COLAR, "Ctrl+V").disabled(!sistema::area_tem_imagem()),
        item("Selecionar Tudo", C_SEL_TUDO, "Ctrl+A").disabled(vazio),
        item("Apagar", C_APAGAR, "Delete").disabled(vazio),
        Item::sep(),
        item("Buscar…", C_BUSCAR, "Ctrl+F").disabled(vazio),
    ];
    let mut ferramentas = vec![
        item("Marcar", C_MARCAR, "Ctrl+Shift+A").checked(a().markup).disabled(vazio),
        Item::sep(),
        item("Girar à Esquerda", C_ROT_E, "Ctrl+L").disabled(vazio),
        item("Girar à Direita", C_ROT_D, "Ctrl+R").disabled(vazio),
    ];
    if img {
        ferramentas.extend([
            item("Inverter Horizontalmente", C_ESPELHAR_H, "Ctrl+Alt+H"),
            item("Inverter Verticalmente", C_ESPELHAR_V, "Ctrl+Alt+V"),
        ]);
    }
    ferramentas.push(item("Recortar", C_RECORTAR, "Ctrl+K").disabled(vazio));
    if img {
        ferramentas.extend([
            item("Ajustar Tamanho…", C_TAMANHO, "Ctrl+Alt+I"),
            item("Ajustar Cor…", C_COR, "Ctrl+Alt+C"),
            Item::sep(),
            item("Remover Fundo", C_FUNDO, "Ctrl+Shift+K"),
            item("Copiar Assunto", C_ASSUNTO, "Ctrl+Shift+C"),
        ]);
    } else {
        ferramentas.extend([
            Item::sep(),
            item("Destacar", C_DESTACAR, "Ctrl+Shift+H").disabled(!sel_texto),
            item("Sublinhar", C_SUBLINHAR, "Ctrl+Shift+U").disabled(!sel_texto),
            item("Riscar", C_RISCAR, "Ctrl+Shift+X").disabled(!sel_texto),
            Item::sep(),
            item("Inserir Páginas de Arquivo…", C_INSERIR, "Ctrl+Shift+I"),
        ]);
    }
    ferramentas.extend([Item::sep(), item("Detectar Texto", C_OCR, "Ctrl+Shift+O").disabled(vazio)]);
    let mut ver = vec![
        item("Ampliar", C_ZOOM_MAIS, "Ctrl++"),
        item("Reduzir", C_ZOOM_MENOS, "Ctrl+-"),
        item("Tamanho Real", C_REAL, "Ctrl+0"),
        item("Ajustar à Janela", C_AJUSTAR, "Ctrl+9"),
        Item::sep(),
    ];
    if pdf {
        let v = a().prefs.vista;
        ver.extend([
            item("Rolagem Contínua", C_VISTA, "Ctrl+1").checked(v == 0),
            item("Uma Página", C_VISTA + 1, "Ctrl+2").checked(v == 1),
            item("Duas Páginas", C_VISTA + 2, "Ctrl+3").checked(v == 2),
            Item::sep(),
        ]);
    }
    if lateral::tem() {
        for (k, n) in lateral::NOMES.iter().enumerate() {
            ver.push(item(n, C_LATERAL + k as i32, &format!("Ctrl+Alt+{}", k + 1)).checked(lateral::modo() == k as i32));
        }
        ver.push(Item::sep());
    }
    ver.extend([
        item("Lupa", C_LUPA, "`").checked(a().lupa),
        item("Apresentação de Slides", C_APRESENTAR, "Ctrl+Shift+F"),
        item("Tela Cheia", C_TELA, "F11").checked(a().tela_cheia.is_some()),
    ]);
    let ir = vec![
        item("Voltar", C_VOLTAR, "Ctrl+[").disabled(a().voltar.is_empty()),
        item("Avançar", C_AVANCAR, "Ctrl+]").disabled(a().avancar.is_empty()),
        item("Ir para a Página…", C_IR, "Ctrl+Alt+G").disabled(a().pages.len() < 2),
        item("Adicionar Marcador", C_MARCADOR, "Ctrl+D").checked(lateral::marcado(current_page())).disabled(!pdf),
    ];
    let itens = vec![
        Item::new(tr("Arquivo"), 0).sub(arquivo),
        Item::new(tr("Editar"), 0).sub(editar),
        Item::new(tr("Visualizar"), 0).sub(ver).disabled(vazio),
        Item::new(tr("Ir"), 0).sub(ir).disabled(vazio),
        Item::new(tr("Ferramentas"), 0).sub(ferramentas),
        Item::sep(),
        item("Informações", C_INFO, "Ctrl+I").disabled(vazio),
        item("Ajustes…", C_AJUSTES, "Ctrl+,"),
    ];
    let c = mostrar_menu(&itens, r.left, r.bottom + 4.0);
    if c > 0 {
        comando(c);
    }
}

fn menu_versoes() {
    if a().path.is_empty() {
        return;
    }
    let v = doc::versoes(&a().path);
    if v.is_empty() {
        message_box(&tr("Ainda não há versões anteriores deste arquivo. Elas são guardadas a cada vez que você salva."), &tr("Pré-Visualização"), MB_OK | MB_ICONINFORMATION);
        return;
    }
    let itens: Vec<Item> = v
        .iter()
        .enumerate()
        .map(|(k, (_, t))| {
            let d = comum::app2d::from_min(t / 60);
            Item::new(cf!(tr("Voltar à versão de %s"), format!("{}-{:02}-{:02} {:02}:{:02}", d.wYear, d.wMonth, d.wDay, d.wHour, d.wMinute)), k as i32 + 1)
        })
        .collect();
    let (vw, _) = view_size();
    let k = mostrar_menu(&itens, side_w() + vw / 2.0 - 120.0, a().tb + 24.0);
    if k > 0 {
        if let Some((arq, _)) = v.get(k as usize - 1) {
            doc::reverter(arq);
        }
    }
}

/// botão direito na página (quando não é o menu do texto nem o das páginas do PDF)
pub fn menu_imagem(x: i32, y: i32) {
    let mut p = POINT { x, y };
    unsafe {
        let _ = ClientToScreen(a().hwnd, &mut p);
    }
    let itens = [
        item("Copiar", C_COPIAR, "Ctrl+C"),
        item("Colar", C_COLAR, "Ctrl+V").disabled(!sistema::area_tem_imagem()),
        Item::sep(),
        item("Girar à Esquerda", C_ROT_E, "Ctrl+L"),
        item("Girar à Direita", C_ROT_D, "Ctrl+R"),
        item("Inverter Horizontalmente", C_ESPELHAR_H, ""),
        Item::sep(),
        item("Remover Fundo", C_FUNDO, ""),
        item("Copiar Assunto", C_ASSUNTO, ""),
        item("Ajustar Cor…", C_COR, ""),
        item("Ajustar Tamanho…", C_TAMANHO, ""),
        Item::sep(),
        item("Informações", C_INFO, "Ctrl+I"),
    ];
    let c = ctxmenu::show_items(a().hwnd, p, &itens);
    if c > 0 {
        comando(c);
    }
}

// ------------------------------------------------------------------ área de transferência e seleção

/// a parte escolhida (retângulo ou varinha) como máscara do tamanho da imagem
fn mascara_da_selecao(w_: u32, h: u32) -> Option<Vec<bool>> {
    if let Some(m) = &a().mascara {
        return Some(m.m.clone());
    }
    let (p, q) = a().selecao?;
    let mut m = vec![false; w_ as usize * h as usize];
    let (x0, x1) = (p.x.min(q.x).max(0.0) as u32, (p.x.max(q.x).ceil() as u32).min(w_));
    let (y0, y1) = (p.y.min(q.y).max(0.0) as u32, (p.y.max(q.y).ceil() as u32).min(h));
    for y in y0..y1 {
        for x in x0..x1 {
            m[(y * w_ + x) as usize] = true;
        }
    }
    Some(m)
}

fn caixa_da_selecao() -> Option<(i32, i32, i32, i32)> {
    let (p, q) = a().selecao?;
    Some((p.x.min(q.x) as i32, p.y.min(q.y) as i32, p.x.max(q.x).ceil() as i32, p.y.max(q.y).ceil() as i32))
}

fn copiar(cortar: bool) {
    if busca::selecionado() && !cortar {
        busca::copiar();
        return;
    }
    // a figura colada e escolhida vai como ela é
    if let Some(f) = a().sel.and_then(|i| a().anns.get(i)).and_then(|an| an.fig.clone()) {
        if sistema::copiar_imagem(&f) {
            aviso_copiado();
            if cortar {
                marca::apagar_escolhida();
            }
        }
        return;
    }
    if a().pdf {
        match (a().selecao, a().pages.get(a().sel_pg.max(0) as usize)) {
            (Some((p0, p1)), Some(pg)) if !pg.px.is_empty() => {
                let k = pg.pw as f32 / pg.w.max(1.0);
                let inteira = imagem::Img { w: pg.pw, h: pg.ph, px: pg.px.clone() };
                let r = imagem::recortar(&inteira, (p0.x.min(p1.x) * k) as i32, (p0.y.min(p1.y) * k) as i32, (p0.x.max(p1.x) * k) as i32, (p0.y.max(p1.y) * k) as i32);
                if r.is_some_and(|r| sistema::copiar_imagem(&r)) {
                    aviso_copiado();
                }
            }
            _ => copiar_pagina(),
        }
        return;
    }
    let Some(img) = doc::achatar() else { return };
    let parte = if let Some(m) = &a().mascara {
        let alfa: Vec<u8> = m.m.iter().map(|&s| if s { 255 } else { 0 }).collect();
        imagem::caixa_da_mascara(&alfa, img.w).and_then(|c| imagem::recortar(&imagem::com_mascara(&img, &alfa), c.0, c.1, c.2, c.3))
    } else if let Some(c) = caixa_da_selecao() {
        imagem::recortar(&img, c.0, c.1, c.2, c.3)
    } else {
        Some(img)
    };
    if parte.is_some_and(|p| sistema::copiar_imagem(&p)) {
        aviso_copiado();
        if cortar && (a().selecao.is_some() || a().mascara.is_some()) {
            apagar();
        }
    }
}

fn colar() {
    let Some(img) = sistema::colar_imagem() else { return };
    if a().pages.is_empty() {
        doc::novo_da_area();
    } else {
        marca::colar_figura(img);
    }
}

pub fn selecionar_tudo() {
    if a().pages.is_empty() {
        return;
    }
    if lateral::folha() {
        lateral::selecionar_todas();
    } else if !a().pdf && (a().markup || !a().pages.first().and_then(|p| p.palavras.as_ref()).is_some_and(|p| !p.is_empty())) {
        // imagem sem texto lido (ou marcando): a imagem toda
        a().sel_pg = 0;
        a().mascara = None;
        a().selecao = Some((pt(0.0, 0.0), pt(a().img.w as f32, a().img.h as f32)));
        set_markup(true);
        a().tool = T_CROP;
        invalidate();
    } else {
        busca::selecionar_tudo();
    }
}

/// Delete: a área escolhida, a marca escolhida ou as páginas escolhidas
pub fn apagar() {
    if !a().pdf && (a().mascara.is_some() || a().selecao.is_some()) {
        let Some(img) = doc::achatar() else { return };
        let Some(m) = mascara_da_selecao(img.w, img.h) else { return };
        doc::trocar_imagem(imagem::apagar(&img, &m), true);
        return;
    }
    if marca::apagar_escolhida() {
        return;
    }
    // só com miniaturas escolhidas: nunca a página atual sem pedir
    if a().pdf && !a().marcados.is_empty() && (lateral::visivel() || lateral::folha()) {
        let v: Vec<usize> = a().marcados.iter().copied().collect();
        edicao::apagar_paginas(&v);
    }
}

pub fn recortar() {
    let Some((p, q)) = a().selecao else { return };
    if a().pdf {
        let i = a().sel_pg.max(0) as usize;
        let Some(pg) = a().pages.get(i) else { return };
        let area = [p.x.min(q.x) / pg.w, p.y.min(q.y) / pg.h, p.x.max(q.x) / pg.w, p.y.max(q.y) / pg.h];
        // as marcas não salvas estão nas medidas da página inteira
        if a().anns.iter().any(|an| an.page == i as i32) {
            doc::salvar();
            if doc::sujo() {
                return;
            }
        }
        if edicao::mudar(|d| paginas::recortar(d, i, area)) {
            a().selecao = None;
        }
    } else {
        let Some(c) = caixa_da_selecao() else { return };
        let Some(img) = doc::achatar() else { return };
        if let Some(r) = imagem::recortar(&img, c.0, c.1, c.2, c.3) {
            doc::trocar_imagem(r, true);
        }
    }
    invalidate();
}

// ------------------------------------------------------------------ abrir

pub fn open_dialog() {
    let v = sistema::escolher_varios();
    if !v.is_empty() {
        doc::abrir_varios(&v);
    }
}

/// ← / → numa imagem: a próxima da coleção, da lista do Fotos ou da pasta
pub fn neighbor(dir: i32) {
    if a().pdf || a().path.is_empty() {
        return;
    }
    let cur = a().path.to_lowercase();
    let mut files = a().list.clone();
    if files.len() < 2 || !files.iter().any(|x| x.to_lowercase() == cur) {
        let Some(folder) = std::path::Path::new(&a().path).parent().map(|p| p.to_path_buf()) else { return };
        let Ok(rd) = std::fs::read_dir(&folder) else { return };
        files = rd.flatten().filter(|e| e.file_type().map(|t| t.is_file()).unwrap_or(false)).map(|e| e.path().to_string_lossy().to_string()).filter(|p| sistema::is_image(p)).collect();
        files.sort_by(|x, y| {
            let (wx, wy) = (wz(x), wz(y));
            unsafe { StrCmpLogicalW(pc(&wx), pc(&wy)).cmp(&0) }
        });
    }
    let Some(i) = files.iter().position(|x| x.to_lowercase() == cur) else { return };
    if files.len() < 2 {
        return;
    }
    let n = files.len() as i32;
    let p = files[((i as i32 + dir + n) % n) as usize].clone();
    if doc::pode_largar() {
        a().marcados.clear();
        doc::carregar(&p);
    }
}

// ------------------------------------------------------------------ texto da imagem

/// texto reconhecido na imagem (Windows.Media.Ocr: o mesmo motor do Snipping Tool)
fn ocr_texto(px: &[u8], w: u32, h: u32) -> Option<Vec<String>> {
    let res = leitor::reconhecer(px, w, h)?;
    let linhas = res.Lines().ok()?;
    let mut v = Vec::new();
    for i in 0..linhas.Size().unwrap_or(0) {
        if let Ok(l) = linhas.GetAt(i) {
            if let Ok(t) = l.Text() {
                let t = t.to_string();
                if !t.trim().is_empty() {
                    v.push(t);
                }
            }
        }
    }
    Some(v)
}

/// os pixels da página atual: a imagem, ou a página desenhada do PDF
fn pagina_pixels() -> Option<(Vec<u8>, u32, u32)> {
    if a().pdf {
        let p = a().pages.get(current_page())?;
        if p.px.is_empty() {
            return None;
        }
        Some((p.px.clone(), p.pw, p.ph))
    } else if !a().img.vazia() {
        Some((a().img.px.clone(), a().img.w, a().img.h))
    } else {
        None
    }
}

pub fn detectar_texto() {
    let Some((px, w, h)) = pagina_pixels() else { return };
    let (linhas, ok) = match ocr_texto(&px, w, h) {
        Some(v) if !v.is_empty() => (v, true),
        Some(_) => (vec![tr("Nenhum texto encontrado.")], false),
        None => (vec![tr("Não foi possível ler o texto.")], false),
    };
    painel::fechar();
    a().ocr_linhas = linhas;
    a().ocr_ok = ok;
    a().ocr = true;
    a().ocr_scroll = 0.0;
    invalidate();
}

pub fn ocr_max_scroll() -> f32 {
    let area = a().ocr_area;
    let vis = (area.bottom - 54.0) - (area.top + 44.0);
    (a().ocr_altura - vis).max(0.0)
}

/// a página atual inteira para a área de transferência
pub fn copiar_pagina() {
    let img = if a().pdf { pagina_pixels().map(|(px, w, h)| imagem::Img { w, h, px }) } else { doc::achatar() };
    if img.is_some_and(|i| sistema::copiar_imagem(&i)) {
        aviso_copiado();
    }
}

// Imprimir pelo próprio Pré-Visualização. Antes ia pelo verbo "print" do Windows, que não faz nada quando o leitor
// de PDF padrão não tem esse verbo (o próprio WacOS, o Edge em alguns PCs) (#455).
fn imprime_pagina(dc: HDC, mut px: Vec<u8>, w_: u32, h: u32) {
    use comum::windows::Win32::Graphics::Gdi::*;
    if w_ == 0 || h == 0 || px.len() < (w_ * h * 4) as usize {
        return;
    }
    for c in px.chunks_exact_mut(4) {
        // pré-multiplicado: o transparente sai branco no papel, não preto
        let f = 255 - c[3];
        for k in 0..3 {
            c[k] = c[k].saturating_add(f);
        }
    }
    unsafe {
        let pw = GetDeviceCaps(dc, HORZRES);
        let ph = GetDeviceCaps(dc, VERTRES);
        let s_ = (pw as f64 / w_ as f64).min(ph as f64 / h as f64);
        let (dw, dh) = ((w_ as f64 * s_) as i32, (h as f64 * s_) as i32);
        let mut bi = BITMAPINFO::default();
        bi.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
        bi.bmiHeader.biWidth = w_ as i32;
        bi.bmiHeader.biHeight = -(h as i32);
        bi.bmiHeader.biPlanes = 1;
        bi.bmiHeader.biBitCount = 32;
        bi.bmiHeader.biCompression = BI_RGB.0;
        SetStretchBltMode(dc, HALFTONE);
        let _ = SetBrushOrgEx(dc, 0, 0, None);
        StretchDIBits(dc, (pw - dw) / 2, (ph - dh) / 2, dw, dh, 0, 0, w_ as i32, h as i32, Some(px.as_ptr() as *const c_void), &bi, DIB_RGB_COLORS, SRCCOPY);
    }
}
/// Imprimir: a folha Imprimir do Mac (o Shell a mostra num processo à parte, --folha-imprimir) no lugar do
/// PrintDlgEx do Windows; as escolhas voltam numa linha (comum::impressao) e o DC sai com elas no DEVMODE
pub fn imprimir() {
    use comum::windows::Win32::Storage::Xps::*;
    if a().pages.is_empty() {
        return;
    }
    let pdf = a().pdf;
    let total = a().pages.len().max(1) as u32;
    let nome = if a().path.is_empty() { tr("Sem título") } else { sistema::file_name(&a().path) };
    // com a marcação dentro
    let mut path = edicao::arquivo();
    if pdf && !a().anns.is_empty() {
        let t = sistema::temporario("imprimir.pdf");
        if doc::gravar_pdf(&t.to_string_lossy(), None, false).is_ok() {
            path = t.to_string_lossy().into_owned();
        }
    }
    let img = if pdf { None } else { doc::achatar() };
    std::thread::spawn(move || {
        let saida = std::env::temp_dir().join(format!("wacos-imprimir-{}.txt", std::process::id()));
        let _ = std::fs::remove_file(&saida);
        let shell = std::env::current_exe().map(|e| e.with_file_name(comum::nomes::EXE_SHELL)).unwrap_or_default();
        let st = std::process::Command::new(&shell)
            .arg(format!("--folha-imprimir={}", saida.display()))
            .arg(format!("--paginas={}", if pdf { total } else { 1 }))
            .arg(format!("--nome={nome}"))
            .status();
        let linha = std::fs::read_to_string(&saida).unwrap_or_default();
        let _ = std::fs::remove_file(&saida);
        if !st.as_ref().is_ok_and(|s| s.success()) {
            eprintln!("imprimir: a folha do Shell não abriu ({st:?})");
            return;
        }
        let Some(o) = comum::impressao::Opcoes::de_linha(&linha) else { return }; // Cancelar
        let Some(dc) = comum::impressao::cria_dc(&o) else { return };
        let paginas = if pdf { comum::impressao::paginas(&o.paginas, total) } else { vec![0] };
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            let wn = wz(&nome);
            let di = DOCINFOW { cbSize: std::mem::size_of::<DOCINFOW>() as i32, lpszDocName: pc(&wn), ..Default::default() };
            if StartDocW(dc, &di) <= 0 {
                let _ = DeleteDC(dc);
                return;
            }
            if let Some(img) = img {
                StartPage(dc);
                imprime_pagina(dc, img.px, img.w, img.h);
                EndPage(dc);
            } else if let (Ok(wic), Ok(doc)) = (CoCreateInstance::<_, IWICImagingFactory>(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER), render::open_pdf(&path)) {
                let larg = GetDeviceCaps(dc, HORZRES).max(1);
                let n = doc.PageCount().unwrap_or(0);
                for i in paginas {
                    if i >= n {
                        break;
                    }
                    // até ~300 ppp da página (a resolução da impressora pode passar disso e gastar muita memória)
                    let lp = doc.GetPage(i).and_then(|p| p.Size()).map(|s| (s.Width / 72.0 * 300.0) as i32).unwrap_or(larg);
                    let w_ = larg.min(lp).max(1);
                    if let Ok(Some((pw, ph, px))) = render::render_page(&wic, &doc, i as i32, w_) {
                        StartPage(dc);
                        imprime_pagina(dc, px, pw, ph);
                        EndPage(dc);
                    }
                }
            }
            EndDoc(dc);
            let _ = DeleteDC(dc);
        }
    });
}
