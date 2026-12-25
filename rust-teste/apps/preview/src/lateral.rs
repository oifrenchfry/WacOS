//! A barra lateral (miniaturas, sumário, destaques e notas, marcadores) e a Folha de Contato: escolher várias
//! páginas, arrastar para reordenar, arrastar para fora (vira um PDF novo) e soltar arquivos para juntar.

use std::collections::{BTreeSet, HashMap};

use comum::ctxmenu;

use super::*;

pub const OCULTA: i32 = 0;
pub const MINIATURAS: i32 = 1;
pub const SUMARIO: i32 = 2;
pub const DESTAQUES: i32 = 3;
pub const MARCADORES: i32 = 4;
pub const FOLHA: i32 = 5;
pub const NOMES: [&str; 6] = ["Ocultar Barra Lateral", "Miniaturas", "Índice", "Destaques e Notas", "Marcadores", "Folha de Contato"];

const LARGURA: f32 = 206.0;
const CABECA: f32 = 30.0;

#[derive(Default)]
pub struct Estado {
    pub sumario: Vec<(usize, String, Option<usize>)>,
    pub notas: Vec<pdfx::Anotacao>,
    marcadores: BTreeSet<usize>,
    /// (índice da página, do arquivo ou da linha; onde está na tela)
    hits: Vec<(usize, RectF)>,
    total: f32,
    /// botão apertado numa miniatura: (índice, x, y)
    pegando: Option<(usize, f32, f32)>,
    arrastando: bool,
    /// onde as páginas arrastadas entrariam, e a linha que mostra isso
    destino: Option<(usize, RectF)>,
    /// miniaturas dos arquivos de uma coleção
    arquivos: HashMap<String, Option<ID2D1Bitmap>>,
    cabeca: RectF,
}

pub fn novo_documento() {
    let arquivos = std::mem::take(&mut a().lat.arquivos);
    a().lat = Estado { arquivos, ..Default::default() };
}

pub fn esquecer_miniaturas() {
    a().lat.arquivos.clear();
    for p in a().pages.iter_mut() {
        p.mini = None;
        p.mini_pedida = false;
    }
}

/// o alvo de desenho morreu: os bitmaps também
pub fn esquecer_bitmaps() {
    a().lat.arquivos.clear();
}

/// o que a lista mostra: os arquivos da coleção ou as páginas do PDF
fn colecao() -> bool {
    a().colecao && !a().pdf && a().list.len() > 1
}
fn total_de_itens() -> usize {
    if colecao() {
        a().list.len()
    } else {
        a().pages.len()
    }
}
fn atual() -> usize {
    if colecao() {
        let c = a().path.to_lowercase();
        a().list.iter().position(|x| x.to_lowercase() == c).unwrap_or(0)
    } else {
        current_page()
    }
}

pub fn modo() -> i32 {
    a().prefs.lateral
}

pub fn folha() -> bool {
    modo() == FOLHA && !a().pages.is_empty() && (a().pdf || colecao())
}

pub fn visivel() -> bool {
    if a().pages.is_empty() || a().apresentando || matches!(modo(), OCULTA | FOLHA) {
        return false;
    }
    if a().pdf {
        a().pages.len() > 1 || modo() != MINIATURAS
    } else {
        colecao()
    }
}

pub fn largura() -> f32 {
    if visivel() {
        LARGURA
    } else {
        0.0
    }
}

/// há o que pôr na barra (o botão dela aparece)
pub fn tem() -> bool {
    !a().pages.is_empty() && (a().pdf || colecao())
}

pub fn mudar_modo(m: i32) {
    edicao::commit();
    a().prefs.lateral = m;
    sistema::prefs_gravar();
    a().thumb_scroll = 0.0;
    if matches!(m, SUMARIO | DESTAQUES) {
        ler_estrutura();
    }
    clamp_scroll();
    invalidate();
}

// ------------------------------------------------------------------ sumário, notas, links e marcadores

/// lê do PDF o sumário, as anotações e os links (quando ele abre ou muda)
pub fn ler_estrutura() {
    a().links.clear();
    a().lat.sumario.clear();
    a().lat.notas.clear();
    ler_marcadores();
    if !a().pdf || !edicao::senha().is_empty() {
        return;
    }
    if let Ok(d) = paginas::abrir(std::path::Path::new(&edicao::arquivo())) {
        a().links = pdfx::ligacoes(&d);
        a().lat.sumario = pdfx::sumario(&d);
        a().lat.notas = pdfx::anotacoes(&d);
    }
}

fn arquivo_dos_marcadores() -> std::path::PathBuf {
    data_path("preview_marcadores.txt")
}

fn ler_marcadores() {
    let alvo = a().path.to_lowercase();
    a().lat.marcadores = app2d::read_lines(&arquivo_dos_marcadores())
        .iter()
        .find_map(|l| {
            let (p, v) = l.trim_start_matches('\u{FEFF}').split_once('\t')?;
            (p.to_lowercase() == alvo).then(|| v.split(',').filter_map(|n| n.parse().ok()).collect())
        })
        .unwrap_or_default();
}

pub fn marcado(i: usize) -> bool {
    a().lat.marcadores.contains(&i)
}

pub fn alternar_marcador() {
    if !a().pdf || a().pages.is_empty() || a().path.is_empty() {
        return;
    }
    let i = current_page();
    if !a().lat.marcadores.remove(&i) {
        a().lat.marcadores.insert(i);
    }
    let alvo = a().path.to_lowercase();
    let mut linhas: Vec<String> = app2d::read_lines(&arquivo_dos_marcadores()).into_iter().filter(|l| l.split_once('\t').is_some_and(|(p, _)| p.trim_start_matches('\u{FEFF}').to_lowercase() != alvo)).collect();
    if !a().lat.marcadores.is_empty() {
        let v: Vec<String> = a().lat.marcadores.iter().map(usize::to_string).collect();
        linhas.push(format!("{}\t{}", a().path, v.join(",")));
    }
    if a().foto.is_none() {
        app2d::write_lines(&arquivo_dos_marcadores(), &linhas);
    }
    invalidate();
}

/// as linhas de texto do sumário ou dos destaques: (recuo, título, sublinha, página)
fn linhas() -> Vec<(f32, String, String, Option<usize>)> {
    let pagina = |p: usize| cf!(tr("Página %d"), p as i32 + 1);
    match modo() {
        SUMARIO => a().lat.sumario.iter().map(|(n, t, p)| (*n as f32 * 12.0, t.clone(), p.map(|p| (p + 1).to_string()).unwrap_or_default(), *p)).collect(),
        _ => {
            let rotulo = |tipo: &str| {
                tr(match tipo {
                    "Highlight" => "Destaque",
                    "Underline" => "Sublinhado",
                    "StrikeOut" => "Riscado",
                    "Text" => "Nota",
                    "FreeText" => "Texto",
                    "Ink" => "Desenho",
                    "Stamp" => "Figura",
                    _ => "Forma",
                })
            };
            let mut v: Vec<(usize, f32, String, String)> = a()
                .lat
                .notas
                .iter()
                .map(|n| {
                    let t = if n.texto.is_empty() { rotulo(&n.tipo) } else { n.texto.clone() };
                    let mut sub = format!("{}  ·  {}", rotulo(&n.tipo), pagina(n.pagina));
                    if !n.autor.is_empty() {
                        sub += &format!("  ·  {}", n.autor);
                    }
                    (n.pagina, n.area[1], t, sub)
                })
                .collect();
            // as que ainda não foram salvas
            for an in a().anns.iter() {
                let nome = match an.tool {
                    T_DEST => "Destaque",
                    T_UNDER => "Sublinhado",
                    T_STRIKE => "Riscado",
                    T_NOTE => "Nota",
                    T_TEXT => "Texto",
                    _ => continue,
                };
                let t = if an.text.is_empty() { tr(nome) } else { an.text.clone() };
                let p = an.page.max(0) as usize;
                let y = an.pts.first().map(|q| q.y).unwrap_or(0.0) / a().pages.get(p).map(|p| p.h).unwrap_or(1.0).max(1.0);
                v.push((p, y, t, format!("{}  ·  {}", tr(nome), pagina(p))));
            }
            v.sort_by(|x, y| x.0.cmp(&y.0).then(x.1.total_cmp(&y.1)));
            v.into_iter().map(|(p, _, t, s)| (0.0, t, s, Some(p))).collect()
        }
    }
}

// ------------------------------------------------------------------ desenho

/// o bitmap da miniatura `i`, pedindo se ainda não há
fn miniatura(rt: &ID2D1RenderTarget, i: usize, lado: f32, novas: &mut i32) -> Option<ID2D1Bitmap> {
    if colecao() {
        let p = a().list.get(i)?.clone();
        if let Some(b) = a().lat.arquivos.get(&p) {
            return b.clone();
        }
        if *novas <= 0 {
            // o resto vem nos próximos quadros
            invalidate();
            return None;
        }
        *novas -= 1;
        let px = (lado * sc()) as i32;
        // só o ícone do tipo (PSD, ou um Windows sem o leitor de miniaturas): a própria imagem, reduzida
        let b = comum::util::shell_thumbnail(&p, px, SIIGBF_RESIZETOFIT | SIIGBF_THUMBNAILONLY)
            .or_else(|| {
                let img = sistema::is_image(&p).then(|| std::fs::read(&p).ok()).flatten().and_then(|b| sistema::decodificar(&b))?;
                let m = imagem::reduzir(&img, px.max(1) as u32);
                Some((m.w, m.h, m.px))
            })
            .or_else(|| comum::util::shell_thumbnail(&p, px, SIIGBF_RESIZETOFIT))
            .and_then(|(w_, h, px)| make_bitmap(rt, w_, h, &px));
        a().lat.arquivos.insert(p, b.clone());
        return b;
    }
    if !a().pdf {
        return a().pages.get(i)?.bmp.clone();
    }
    let pede = (lado * sc()).round() as i32;
    let pg = a().pages.get_mut(i)?;
    if pg.mini.is_none() && !pg.mini_pedida {
        pg.mini_pedida = true;
        render::request(i as i32, pede, true);
    }
    let pg = a().pages.get(i)?;
    pg.mini.clone().or_else(|| pg.bmp.clone())
}

fn proporcao(i: usize, b: &Option<ID2D1Bitmap>) -> f32 {
    if !colecao() {
        if let Some(p) = a().pages.get(i).filter(|p| p.w > 0.0) {
            return p.h / p.w;
        }
    }
    match b {
        Some(b) => {
            let s = unsafe { b.GetSize() };
            s.height / s.width.max(1.0)
        }
        None => 0.75,
    }
}

fn rotulo(i: usize) -> String {
    if colecao() {
        a().list.get(i).map(|p| sistema::file_name(p)).unwrap_or_default()
    } else {
        (i + 1).to_string()
    }
}

/// uma miniatura com o rótulo embaixo, numa célula que começa em (x, y) com a largura `larg`
#[allow(clippy::too_many_arguments)]
unsafe fn celula(rt: &ID2D1RenderTarget, br: &ID2D1SolidColorBrush, dark: bool, i: usize, x: f32, y: f32, larg: f32, escolhida: bool, visivel_de: (f32, f32), novas: &mut i32) -> RectF {
    let tw = larg - 34.0;
    // as longe da vista não são carregadas
    let perto = y + tw * 1.4 + 36.0 >= visivel_de.0 && y <= visivel_de.1;
    let b = if perto { miniatura(rt, i, tw, novas) } else { None };
    let prop = proporcao(i, &b);
    let mut th = tw * prop.clamp(0.2, 1.6);
    let mut larg_fig = tw;
    if th > tw * 1.4 {
        th = tw * 1.4;
        larg_fig = th / prop.max(0.2);
    }
    let pr = rf(x + (larg - larg_fig) / 2.0, y + 8.0, x + (larg + larg_fig) / 2.0, y + 8.0 + th);
    let cell = rf(x + 4.0, y, x + larg - 4.0, pr.bottom + 28.0);
    if cell.bottom < visivel_de.0 || cell.top > visivel_de.1 {
        return cell;
    }
    if escolhida {
        br.SetColor(&c2(dark, col(0.33, 0.42, 0.58, 0.85), col(0.55, 0.64, 0.78, 0.85)));
        rt.FillRoundedRectangle(&rr(rf(cell.left, cell.top, cell.right, pr.bottom + 8.0), 8.0, 8.0), br);
    }
    br.SetColor(&col(0.0, 0.0, 0.0, 0.15));
    rt.FillRectangle(&rf(pr.left + 0.5, pr.top + 1.0, pr.right + 0.5, pr.bottom + 1.5), br);
    br.SetColor(&c2(dark && colecao(), col(0.25, 0.25, 0.26, 1.0), col(1.0, 1.0, 1.0, 1.0)));
    rt.FillRectangle(&pr, br);
    if let Some(b) = &b {
        rt.DrawBitmap(b, Some(&pr), 1.0, D2D1_BITMAP_INTERPOLATION_MODE_LINEAR, None);
    }
    if !colecao() && marcado(i) {
        br.SetColor(&col(1.0, 0.23, 0.19, 1.0));
        rt.FillRectangle(&rf(pr.right - 14.0, pr.top, pr.right - 6.0, pr.top + 18.0), br);
    }
    br.SetColor(&c2(dark, col(1.0, 1.0, 1.0, 0.75), col(0.0, 0.0, 0.0, 0.7)));
    txt(rt, br, &rotulo(i), &a().tf_thumb, rf(cell.left, pr.bottom + 8.0, cell.right, pr.bottom + 26.0), true);
    cell
}

/// a coluna à esquerda
pub unsafe fn pintar(rt: &ID2D1RenderTarget, br: &ID2D1SolidColorBrush, dark: bool, vh: f32) {
    let xs = largura();
    if xs == 0.0 {
        if !folha() {
            a().lat.hits.clear();
        }
        return;
    }
    let fim = a().tb + vh;
    br.SetColor(&c2(dark, col(0.17, 0.165, 0.16, 1.0), col(0.93, 0.93, 0.925, 1.0)));
    rt.FillRectangle(&rf(0.0, 0.0, xs, fim), br);
    br.SetColor(&c2(dark, col(0.0, 0.0, 0.0, 0.5), col(0.0, 0.0, 0.0, 0.10)));
    rt.FillRectangle(&rf(xs - 0.5, 0.0, xs, fim), br);
    // o nome do modo (clicar troca)
    let cab = rf(8.0, a().tb + 3.0, xs - 8.0, a().tb + CABECA - 2.0);
    a().lat.cabeca = cab;
    br.SetColor(&c2(dark, col(1.0, 1.0, 1.0, 0.6), col(0.0, 0.0, 0.0, 0.55)));
    let nome = if colecao() { cf!(tr("%d imagens"), a().list.len() as i32) } else { tr(NOMES[modo().clamp(0, FOLHA) as usize]) };
    txt(rt, br, &format!("{nome}  ⌄"), &a().tf_thumb, cab, true);
    let topo = a().tb + CABECA;
    rt.PushAxisAlignedClip(&rf(0.0, topo, xs, fim), D2D1_ANTIALIAS_MODE_ALIASED);
    let mut hits = Vec::new();
    let mut y = topo + 4.0 - a().thumb_scroll;
    let mut novas = 3;
    let m = if colecao() { MINIATURAS } else { modo() };
    match m {
        MINIATURAS | MARCADORES => {
            let quais: Vec<usize> = if m == MARCADORES { a().lat.marcadores.iter().copied().filter(|&i| i < a().pages.len()).collect() } else { (0..total_de_itens()).collect() };
            if quais.is_empty() {
                aviso(rt, br, dark, &tr("Nenhum marcador. Use Ctrl+D para marcar a página."), rf(16.0, y + 8.0, xs - 16.0, y + 120.0));
            }
            let cur = atual();
            for i in quais {
                let escolhida = if a().marcados.is_empty() { i == cur } else { a().marcados.contains(&i) };
                let cell = celula(rt, br, dark, i, 14.0, y, xs - 28.0, escolhida, (topo, fim), &mut novas);
                hits.push((i, cell));
                y = cell.bottom + 6.0;
            }
        }
        _ => {
            let v = linhas();
            if v.is_empty() {
                let t = tr(if m == SUMARIO { "Este PDF não tem índice." } else { "Nenhum destaque ou nota." });
                aviso(rt, br, dark, &t, rf(16.0, y + 8.0, xs - 16.0, y + 120.0));
            }
            for (k, (recuo, titulo, sub, _)) in v.iter().enumerate() {
                let alt = if m == SUMARIO { 24.0 } else { 40.0 };
                let r = rf(8.0, y, xs - 8.0, y + alt);
                if r.bottom > topo && r.top < fim {
                    br.SetColor(&c2(dark, col(1.0, 1.0, 1.0, 0.9), col(0.0, 0.0, 0.0, 0.85)));
                    if m == SUMARIO {
                        txt(rt, br, titulo, &a().tf_sub, rf(r.left + 6.0 + recuo, r.top, r.right - 30.0, r.bottom), true);
                        br.SetColor(&c2(dark, col(1.0, 1.0, 1.0, 0.45), col(0.0, 0.0, 0.0, 0.4)));
                        txt(rt, br, sub, &a().tf_thumb, rf(r.right - 30.0, r.top, r.right, r.bottom), true);
                    } else {
                        txt(rt, br, &titulo.replace('\n', " "), &a().tf_sub, rf(r.left + 6.0, r.top + 2.0, r.right - 4.0, r.top + 20.0), true);
                        br.SetColor(&c2(dark, col(1.0, 1.0, 1.0, 0.45), col(0.0, 0.0, 0.0, 0.45)));
                        txt(rt, br, sub, &a().tf_sub, rf(r.left + 6.0, r.top + 19.0, r.right - 4.0, r.bottom), true);
                    }
                }
                hits.push((k, r));
                y += alt + 2.0;
            }
        }
    }
    if let Some((_, l)) = a().lat.destino {
        br.SetColor(&col(0.0, 0.48, 1.0, 1.0));
        rt.FillRectangle(&l, br);
    }
    a().lat.total = y + a().thumb_scroll - topo + 8.0;
    a().lat.hits = hits;
    rt.PopAxisAlignedClip();
}

unsafe fn aviso(rt: &ID2D1RenderTarget, br: &ID2D1SolidColorBrush, dark: bool, t: &str, r: RectF) {
    br.SetColor(&c2(dark, col(1.0, 1.0, 1.0, 0.45), col(0.0, 0.0, 0.0, 0.45)));
    txt_quebrado(rt, br, t, &a().tf_corpo, r);
}

/// a Folha de Contato: todas as miniaturas na área principal
pub unsafe fn pintar_folha(rt: &ID2D1RenderTarget, br: &ID2D1SolidColorBrush, dark: bool, vw: f32, vh: f32) {
    let topo = a().tb;
    let fim = topo + vh;
    let lado = 172.0;
    let cols = (((vw - 24.0) / lado) as usize).max(1);
    let x0 = (vw - cols as f32 * lado) / 2.0;
    let mut hits = Vec::new();
    let mut y = topo + 16.0 - a().thumb_scroll;
    let mut novas = 4;
    let cur = atual();
    let mut alta = 0.0f32;
    for i in 0..total_de_itens() {
        let c = i % cols;
        let escolhida = if a().marcados.is_empty() { i == cur } else { a().marcados.contains(&i) };
        let cell = celula(rt, br, dark, i, x0 + c as f32 * lado, y, lado, escolhida, (topo, fim), &mut novas);
        hits.push((i, cell));
        alta = alta.max(cell.bottom - y);
        if c + 1 == cols {
            y += alta + 12.0;
            alta = 0.0;
        }
    }
    if let Some((_, l)) = a().lat.destino {
        br.SetColor(&col(0.0, 0.48, 1.0, 1.0));
        rt.FillRectangle(&l, br);
    }
    a().lat.total = y + alta + a().thumb_scroll - topo + 16.0;
    a().lat.hits = hits;
}

// ------------------------------------------------------------------ mouse

fn area(x: f32, y: f32) -> bool {
    if folha() {
        y > a().tb
    } else {
        visivel() && x < LARGURA && y > a().tb
    }
}

fn em(x: f32, y: f32) -> Option<usize> {
    a().lat.hits.iter().find(|h| hit(&h.1, x, y)).map(|h| h.0)
}

fn lista_de_miniaturas() -> bool {
    folha() || colecao() || matches!(modo(), MINIATURAS | MARCADORES)
}

fn ir_ao_item(i: usize) {
    if colecao() {
        if let Some(p) = a().list.get(i).cloned() {
            if p.to_lowercase() != a().path.to_lowercase() && doc::pode_largar() {
                let marcados = a().marcados.clone();
                let rolagem = a().thumb_scroll;
                doc::carregar(&p);
                a().marcados = marcados;
                a().thumb_scroll = rolagem;
            }
        }
    } else {
        pular_para(i as i32);
    }
}

pub fn menu_de_modos() {
    menu_de_modos_em(a().lat.cabeca);
}

/// o menu dos modos embaixo de `r` (o botão da barra de ferramentas ou o título da coluna)
pub fn menu_de_modos_em(r: RectF) {
    let s = sc();
    let mut p = POINT { x: (r.left * s) as i32, y: (r.bottom * s) as i32 };
    unsafe {
        let _ = ClientToScreen(a().hwnd, &mut p);
    }
    let itens: Vec<ctxmenu::Item> = NOMES.iter().enumerate().map(|(k, n)| ctxmenu::Item::new(tr(n), k as i32 + 1).checked(k as i32 == modo())).collect();
    let k = ctxmenu::show_items(a().hwnd, p, &itens);
    if k > 0 {
        mudar_modo(k - 1);
    }
}

/// true = o clique foi na barra ou na folha
pub fn apertou(x: f32, y: f32, ctrl: bool, shift: bool) -> bool {
    if !area(x, y) {
        return false;
    }
    edicao::commit();
    marca::commit_text();
    if !folha() && hit(&a().lat.cabeca, x, y) {
        if !colecao() {
            menu_de_modos();
        }
        return true;
    }
    let Some(i) = em(x, y) else {
        a().marcados.clear();
        invalidate();
        return true;
    };
    if !lista_de_miniaturas() {
        if let Some(Some(p)) = linhas().get(i).map(|l| l.3) {
            pular_para(p as i32);
        }
        return true;
    }
    if ctrl {
        if a().marcados.is_empty() {
            let c = atual();
            a().marcados.insert(c);
        }
        if !a().marcados.remove(&i) {
            a().marcados.insert(i);
        }
    } else if shift {
        let de = atual();
        a().marcados = (de.min(i)..=de.max(i)).collect();
    } else {
        if !a().marcados.contains(&i) {
            a().marcados.clear();
        }
        a().lat.pegando = Some((i, x, y));
        unsafe {
            SetCapture(a().hwnd);
        }
    }
    invalidate();
    true
}

/// os escolhidos, ou só `i`
fn grupo(i: usize) -> Vec<usize> {
    if a().marcados.contains(&i) {
        a().marcados.iter().copied().collect()
    } else {
        vec![i]
    }
}

fn arrastar_para_fora(quais: &[usize]) {
    if colecao() {
        let v: Vec<String> = quais.iter().filter_map(|&i| a().list.get(i).cloned()).collect();
        sistema::arrastar(&v);
        return;
    }
    if !a().pdf {
        return;
    }
    let base = sistema::sem_extensao(&a().path);
    let nome = if quais.len() == 1 {
        format!("{base} - {}.pdf", quais[0] + 1)
    } else {
        format!("{base} - {}.pdf", cf!(tr("%d páginas"), quais.len() as i32))
    };
    let t = sistema::temporario(&nome);
    let ok = paginas::abrir(std::path::Path::new(&edicao::arquivo())).and_then(|d| pdfx::extrair(&d, quais)).and_then(|mut d| d.save(&t).map(|_| ()).map_err(|e| e.to_string()));
    match ok {
        Ok(()) => sistema::arrastar(&[t.to_string_lossy().into_owned()]),
        Err(e) => eprintln!("arrastar páginas: {e}"),
    }
}

/// true = o movimento é de um arrasto de miniaturas
pub fn moveu(x: f32, y: f32) -> bool {
    let Some((i, x0, y0)) = a().lat.pegando else { return false };
    if !a().lat.arrastando && (x - x0).hypot(y - y0) < 6.0 {
        return true;
    }
    a().lat.arrastando = true;
    let (vw, vh) = view_size();
    let dentro = if folha() { y > a().tb && y < a().tb + vh && x > 0.0 && x < vw } else { x >= 0.0 && x < LARGURA && y > a().tb && y < a().tb + vh };
    if !dentro {
        let quais = grupo(i);
        cancelar();
        arrastar_para_fora(&quais);
        return true;
    }
    // reordenar só as páginas de um PDF, na ordem delas
    if a().pdf && (folha() || modo() == MINIATURAS) {
        let na_folha = folha();
        a().lat.destino = a().lat.hits.iter().find(|h| hit(&h.1, x, y)).map(|&(k, r)| {
            if na_folha {
                let antes = x < (r.left + r.right) / 2.0;
                let lx = if antes { r.left - 3.0 } else { r.right + 1.0 };
                (if antes { k } else { k + 1 }, rf(lx, r.top + 4.0, lx + 2.5, r.bottom - 4.0))
            } else {
                let antes = y < (r.top + r.bottom) / 2.0;
                let ly = if antes { r.top - 4.0 } else { r.bottom + 1.0 };
                (if antes { k } else { k + 1 }, rf(r.left + 6.0, ly, r.right - 6.0, ly + 2.5))
            }
        });
        // rola perto das pontas
        if y < a().tb + 40.0 {
            a().thumb_scroll = (a().thumb_scroll - 14.0).max(0.0);
        } else if y > a().tb + vh - 30.0 {
            a().thumb_scroll = (a().thumb_scroll + 14.0).min((a().lat.total - vh).max(0.0));
        }
    }
    invalidate();
    true
}

pub fn cancelar() {
    a().lat.pegando = None;
    a().lat.arrastando = false;
    a().lat.destino = None;
    unsafe {
        let _ = ReleaseCapture();
    }
    invalidate();
}

pub fn soltou() -> bool {
    let Some((i, ..)) = a().lat.pegando else { return false };
    let (arrastou, destino) = (a().lat.arrastando, a().lat.destino.map(|d| d.0));
    cancelar();
    if !arrastou {
        a().marcados.clear();
        ir_ao_item(i);
    } else if let Some(em) = destino {
        reordenar(&grupo(i), em);
    }
    invalidate();
    true
}

/// leva as páginas `quais` para antes da posição `em`
fn reordenar(quais: &[usize], em: usize) {
    let n = a().pages.len();
    let fora: BTreeSet<usize> = quais.iter().copied().filter(|&i| i < n).collect();
    let mut ordem: Vec<usize> = (0..n).filter(|i| !fora.contains(i)).collect();
    let pos = (0..em.min(n)).filter(|i| !fora.contains(i)).count();
    ordem.splice(pos..pos, fora.iter().copied());
    if ordem.iter().enumerate().all(|(k, &i)| k == i) {
        return;
    }
    if edicao::mudar(|d| paginas::reordenar(d, &ordem)) {
        edicao::remapear(|p| ordem.iter().position(|&i| i == p));
        a().marcados = (pos..pos + fora.len()).collect();
    }
}

pub fn duplo(x: f32, y: f32) -> bool {
    if !area(x, y) {
        return false;
    }
    if folha() {
        if let Some(i) = em(x, y) {
            cancelar();
            a().marcados.clear();
            mudar_modo(MINIATURAS);
            ir_ao_item(i);
        }
    }
    true
}

pub fn roda(x: f32, y: f32, d: f32) -> bool {
    if !area(x, y) {
        return false;
    }
    let (_, vh) = view_size();
    let max = (a().lat.total - (vh - CABECA)).max(0.0);
    comum::liquido::rolar_campo(&mut a().thumb_scroll, -d * 80.0, max, a().hwnd);
    invalidate();
    true
}

/// botão direito numa miniatura
pub fn menu(x: f32, y: f32, px: i32, py: i32) -> bool {
    if !area(x, y) {
        return false;
    }
    let Some(i) = em(x, y).filter(|_| lista_de_miniaturas()) else {
        menu_de_modos();
        return true;
    };
    if !a().marcados.contains(&i) {
        a().marcados.clear();
    }
    if a().pdf {
        edicao::menu_pagina(i, px, py);
        return true;
    }
    let mut p = POINT { x: px, y: py };
    unsafe {
        let _ = ClientToScreen(a().hwnd, &mut p);
    }
    let itens = [
        ctxmenu::Item::new(tr("Abrir"), 1),
        ctxmenu::Item::new(tr("Selecionar Todas"), 2),
        ctxmenu::Item::sep(),
        ctxmenu::Item::new(tr("Girar à Esquerda"), 3),
        ctxmenu::Item::new(tr("Girar à Direita"), 4),
        ctxmenu::Item::new(tr("Exportar…"), 5),
    ];
    match ctxmenu::show_items(a().hwnd, p, &itens) {
        1 => ir_ao_item(i),
        2 => selecionar_todas(),
        k @ (3 | 4) => {
            if a().marcados.len() > 1 {
                doc::girar(if k == 4 { 1 } else { 3 });
            } else {
                ir_ao_item(i);
                doc::girar(if k == 4 { 1 } else { 3 });
            }
        }
        5 => painel::exportar(),
        _ => {}
    }
    invalidate();
    true
}

pub fn selecionar_todas() {
    a().marcados = (0..total_de_itens()).collect();
    invalidate();
}

/// arquivos soltos em cima da barra entram no documento (imagens viram páginas); true = tratado
pub fn soltar_arquivos(arquivos: &[String], x: f32, y: f32) -> bool {
    if !a().pdf || !area(x, y) {
        return false;
    }
    let em = em(x, y)
        .filter(|_| lista_de_miniaturas())
        .map(|i| {
            let r = a().lat.hits.iter().find(|h| h.0 == i).map(|h| h.1).unwrap_or_default();
            if y < (r.top + r.bottom) / 2.0 {
                i
            } else {
                i + 1
            }
        })
        .unwrap_or(a().pages.len());
    edicao::inserir_arquivos(arquivos, em);
    true
}
