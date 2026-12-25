//! Os painéis por cima do documento: Exportar, Ajustar Tamanho, Ajustar Cor, Informações (o Inspetor), Ajustes e
//! Ir para a Página. Um só desenho de controles (campos, barras, escolhas, caixas e botões) para todos.

use comum::campo::TextField;
use comum::ctxmenu;

use super::*;
use imagem::Ajuste;

pub const T_ESTIMA: usize = 12;

#[derive(Clone, Copy, PartialEq)]
pub enum Tipo {
    Exportar,
    Tamanho,
    Cores,
    Info,
    Ajustes,
    IrPara,
}

pub enum Item {
    Nota(String),
    Dado(String, String),
    Campo(String, TextField, bool),
    /// rótulo, valor, mínimo, máximo
    Barra(String, f32, f32, f32),
    Escolha(String, Vec<String>, usize),
    Marca(String, bool),
}

pub struct Painel {
    pub tipo: Tipo,
    titulo: String,
    itens: Vec<(i32, Item)>,
    botoes: Vec<(String, i32)>,
    foco: Option<usize>,
    arrastando: Option<usize>,
    scroll: f32,
    altura: f32,
    area: RectF,
    corpo: RectF,
    rets: Vec<(usize, RectF)>,
    rets_botoes: Vec<(i32, RectF)>,
    fechar: RectF,
    /// Ajustar Tamanho: a proporção e o tamanho de partida
    base: (u32, u32),
    /// Informações: onde a foto foi tirada
    gps: Option<(f64, f64)>,
}

const B_CANCELA: i32 = 0;
const B_OK: i32 = 1;
const B_AUTO: i32 = 2;
const B_ZERAR: i32 = 3;
const B_SEM_GPS: i32 = 4;
const B_MAPA: i32 = 5;
const B_SEM_NOTAS: i32 = 6;
const B_SEM_LINKS: i32 = 7;

fn novo(tipo: Tipo, titulo: &str, itens: Vec<(i32, Item)>, botoes: Vec<(&str, i32)>) -> Painel {
    Painel {
        tipo,
        titulo: tr(titulo),
        foco: itens.iter().position(|(_, i)| matches!(i, Item::Campo(..))),
        itens,
        botoes: botoes.into_iter().map(|(t, i)| (tr(t), i)).collect(),
        arrastando: None,
        scroll: 0.0,
        altura: 0.0,
        area: RectF::default(),
        corpo: RectF::default(),
        rets: Vec::new(),
        rets_botoes: Vec::new(),
        fechar: RectF::default(),
        base: (0, 0),
        gps: None,
    }
}

fn campo(t: &str, valor: &str, senha: bool) -> Item {
    let mut c = TextField::default();
    c.set_text(valor, true);
    Item::Campo(tr(t), c, senha)
}

fn abrir(p: Painel) {
    doc::commit_edicoes();
    fechar();
    a().ocr = false;
    a().painel = Some(p);
    invalidate();
}

pub fn fechar() {
    unsafe {
        let _ = KillTimer(a().hwnd, T_ESTIMA);
    }
    a().painel = None;
    a().previa = None;
    invalidate();
}

// ------------------------------------------------------------------ cada painel

pub fn exportar() {
    if a().pages.is_empty() {
        return;
    }
    let mut formatos = vec!["PDF".to_string()];
    formatos.extend(doc::FORMATOS.iter().map(|f| f.nome().to_string()));
    let atual = if a().pdf { 0 } else { sistema::Formato::da_extensao(&sistema::ext_of(&a().path)).and_then(|f| doc::FORMATOS.iter().position(|&x| x == f)).map(|i| i + 1).unwrap_or(2) };
    let mut itens = vec![
        (1, Item::Escolha(tr("Formato"), formatos, atual)),
        (2, Item::Barra(tr("Qualidade (JPEG e HEIC)"), 85.0, 10.0, 100.0)),
        (4, Item::Marca(tr("Reduzir o tamanho do arquivo (PDF)"), false)),
        (3, campo("Senha para abrir (PDF, opcional)", "", true)),
    ];
    if a().pdf && a().pages.len() > 1 {
        itens.push((5, Item::Marca(tr("Só a página atual"), false)));
    }
    let n = doc::escolhidos().len();
    if n > 1 {
        itens.push((6, Item::Nota(cf!(tr("%d imagens selecionadas: em PDF viram um só documento."), n as i32))));
    }
    let mut p = novo(Tipo::Exportar, "Exportar", itens, vec![("Cancelar", B_CANCELA), ("Exportar…", B_OK)]);
    p.foco = None;
    abrir(p);
}

pub fn tamanho() {
    if a().pdf || a().img.vazia() {
        return;
    }
    let (w, h) = (a().img.w, a().img.h);
    let itens = vec![
        (1, campo("Largura (pixels)", &w.to_string(), false)),
        (2, campo("Altura (pixels)", &h.to_string(), false)),
        (3, Item::Barra(tr("Porcentagem"), 100.0, 1.0, 200.0)),
        (4, Item::Marca(tr("Manter a proporção"), true)),
        (5, Item::Dado(tr("Tamanho do arquivo estimado"), String::new())),
    ];
    let mut p = novo(Tipo::Tamanho, "Ajustar Tamanho", itens, vec![("Cancelar", B_CANCELA), ("OK", B_OK)]);
    p.base = (w, h);
    abrir(p);
    estimar_depois();
}

pub fn cores() {
    if a().pdf || a().img.vazia() {
        return;
    }
    let b = |i: i32, t: &str, min: f32| (i, Item::Barra(tr(t), 0.0, min, 100.0));
    let itens = vec![
        b(1, "Exposição", -100.0),
        b(2, "Contraste", -100.0),
        b(3, "Altas Luzes", -100.0),
        b(4, "Sombras", -100.0),
        b(5, "Saturação", -100.0),
        b(6, "Temperatura", -100.0),
        b(7, "Tonalidade", -100.0),
        b(8, "Sépia", 0.0),
        b(9, "Nitidez", 0.0),
    ];
    let p = novo(Tipo::Cores, "Ajustar Cor", itens, vec![("Níveis Automáticos", B_AUTO), ("Redefinir", B_ZERAR), ("Cancelar", B_CANCELA), ("OK", B_OK)]);
    let mut p = p;
    p.base = (0, 1000); // níveis: preto e branco, em milésimos
    abrir(p);
}

pub fn ajustes() {
    let pr = a().prefs.clone();
    let telas = TELAS.iter().map(|t| tr(t.0)).collect();
    let itens = vec![
        (1, Item::Marca(tr("Pôr meu nome nas anotações"), pr.autor_nas_notas)),
        (2, campo("Nome nas anotações", &pr.autor, false)),
        (3, Item::Escolha(tr("Cor em volta do documento"), telas, pr.tela.min(TELAS.len() - 1))),
        (4, Item::Marca(tr("Aparência escura para PDF (no modo escuro)"), pr.pdf_escuro)),
    ];
    abrir(novo(Tipo::Ajustes, "Ajustes", itens, vec![("Cancelar", B_CANCELA), ("OK", B_OK)]));
}

pub fn ir_para() {
    if a().pages.len() < 2 {
        return;
    }
    let n = a().pages.len();
    let rot = cf!(tr("Página (1 a %d)"), n as i32);
    let mut c = TextField::default();
    c.set_text(&(current_page() + 1).to_string(), true);
    abrir(novo(Tipo::IrPara, "Ir para a Página", vec![(1, Item::Campo(rot, c, false))], vec![("Cancelar", B_CANCELA), ("Ir", B_OK)]));
}

fn bytes_legiveis(n: u64) -> String {
    if n >= 1 << 20 {
        format!("{:.1} MB", n as f64 / (1u64 << 20) as f64)
    } else if n >= 1024 {
        format!("{} KB", n / 1024)
    } else {
        format!("{n} B")
    }
}

/// D:20261225143000 ou 2026:12:25 14:30:00 vira 2026-12-25 14:30
fn data_legivel(s: &str) -> String {
    let d: String = s.trim_start_matches("D:").chars().filter(char::is_ascii_digit).collect();
    if d.len() >= 12 {
        format!("{}-{}-{} {}:{}", &d[0..4], &d[4..6], &d[6..8], &d[8..10], &d[10..12])
    } else {
        s.to_string()
    }
}

fn itens_info() -> (Vec<(i32, Item)>, Vec<(&'static str, i32)>, Option<(f64, f64)>) {
    let mut v: Vec<(i32, Item)> = Vec::new();
    let mut botoes = Vec::new();
    let mut gps = None;
    let mut dado = |k: &str, x: String| {
        if !x.is_empty() {
            v.push((0, Item::Dado(tr(k), x)));
        }
    };
    let path = a().path.clone();
    dado("Nome", if path.is_empty() { tr("Sem título") } else { sistema::file_name(&path) });
    let meta = std::fs::metadata(&path).ok();
    if let Some(m) = &meta {
        dado("Tamanho", bytes_legiveis(m.len()));
    }
    if a().pdf {
        dado("Tipo", "PDF".into());
        dado("Páginas", a().pages.len().to_string());
        if let Some(p) = a().pages.get(current_page()) {
            dado("Tamanho da página", format!("{:.0} × {:.0} mm", p.w / 96.0 * 25.4, p.h / 96.0 * 25.4));
        }
        if let Ok(d) = paginas::abrir(std::path::Path::new(&edicao::arquivo())) {
            for (k, x) in pdfx::info(&d) {
                let rotulo = match k {
                    "Version" => "Versão do PDF",
                    "Title" => "Título",
                    "Author" => "Autor",
                    "Subject" => "Assunto",
                    "Keywords" => "Palavras-chave",
                    "Creator" => "Criado com",
                    "Producer" => "Gerado por",
                    "CreationDate" => "Criado em",
                    "ModDate" => "Modificado em",
                    _ => continue,
                };
                dado(rotulo, if k.ends_with("Date") { data_legivel(&x) } else { x });
            }
            let notas = pdfx::anotacoes(&d);
            let links = pdfx::ligacoes(&d).len();
            let mut autores: Vec<&str> = notas.iter().map(|n| n.autor.as_str()).filter(|s| !s.is_empty()).collect();
            autores.sort_unstable();
            autores.dedup();
            dado("Anotações", notas.len().to_string());
            dado("Quem anotou", autores.join(", "));
            dado("Links", links.to_string());
            if !notas.is_empty() {
                botoes.push(("Apagar Anotações", B_SEM_NOTAS));
            }
            if links > 0 {
                botoes.push(("Remover Links", B_SEM_LINKS));
            }
        } else if !edicao::senha().is_empty() {
            dado("Segurança", tr("Protegido por senha"));
        }
    } else {
        dado("Tipo", sistema::ext_of(&path).to_uppercase());
        dado("Dimensões", format!("{} × {}", a().img.w, a().img.h));
        dado("Transparência", tr(if a().img.opaca() { "Não" } else { "Sim" }));
        let bytes = std::fs::read(&path).unwrap_or_default();
        if exif::gerado_por_ia(&bytes) {
            dado("Inteligência artificial", tr("Os metadados dizem que foi gerada ou editada com IA"));
        }
        if let Some(x) = exif::ler(&bytes) {
            let camera = format!("{} {}", x.fabricante, x.modelo).trim().to_string();
            dado("Câmera", camera);
            dado("Lente", x.lente);
            dado("Exposição", [x.exposicao, x.abertura].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join("  "));
            dado("ISO", x.iso);
            dado("Distância focal", x.focal);
            dado("Programa", x.programa);
            dado("Capturada em", data_legivel(&x.data));
            if let Some((lat, lon)) = x.gps {
                dado("Localização", format!("{lat:.5}, {lon:.5}"));
                gps = Some((lat, lon));
                botoes.push(("Mostrar no Mapa", B_MAPA));
                botoes.push(("Remover Localização", B_SEM_GPS));
            }
        }
    }
    if let Some(t) = meta.and_then(|m| m.modified().ok()).and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()) {
        let d = comum::app2d::from_min(t.as_secs() as i64 / 60);
        dado("Arquivo alterado em", format!("{}-{:02}-{:02} {:02}:{:02}", d.wYear, d.wMonth, d.wDay, d.wHour, d.wMinute));
    }
    (v, botoes, gps)
}

pub fn informacoes() {
    if a().pages.is_empty() {
        return;
    }
    if a().painel.as_ref().is_some_and(|p| p.tipo == Tipo::Info) {
        fechar();
        return;
    }
    let (itens, botoes, gps) = itens_info();
    let mut p = novo(Tipo::Info, "Informações", itens, botoes);
    p.gps = gps;
    abrir(p);
}

fn atualizar_info() {
    if a().painel.as_ref().is_some_and(|p| p.tipo == Tipo::Info) {
        a().painel = None;
        informacoes();
    }
}

// ------------------------------------------------------------------ valores

impl Painel {
    fn item(&mut self, id: i32) -> Option<&mut Item> {
        self.itens.iter_mut().find(|x| x.0 == id).map(|x| &mut x.1)
    }
    fn barra(&mut self, id: i32) -> f32 {
        match self.item(id) {
            Some(Item::Barra(_, v, _, _)) => *v,
            _ => 0.0,
        }
    }
    fn texto(&mut self, id: i32) -> String {
        match self.item(id) {
            Some(Item::Campo(_, c, _)) => c.string(),
            _ => String::new(),
        }
    }
    fn marca(&mut self, id: i32) -> bool {
        matches!(self.item(id), Some(Item::Marca(_, true)))
    }
    fn escolha(&mut self, id: i32) -> usize {
        match self.item(id) {
            Some(Item::Escolha(_, _, s)) => *s,
            _ => 0,
        }
    }
    fn por_texto(&mut self, id: i32, t: &str) {
        if let Some(Item::Campo(_, c, _)) = self.item(id) {
            c.set_text(t, false);
        }
    }
}

fn medidas(p: &mut Painel) -> (u32, u32) {
    (p.texto(1).trim().parse().unwrap_or(0), p.texto(2).trim().parse().unwrap_or(0))
}

fn ajuste_do_painel(p: &mut Painel) -> Ajuste {
    let base = p.base;
    let mut v = |i| p.barra(i) / 100.0;
    Ajuste { exposicao: v(1), contraste: v(2), altas: v(3), sombras: v(4), saturacao: v(5), temperatura: v(6), tonalidade: v(7), sepia: v(8), nitidez: v(9), preto: base.0 as f32 / 1000.0, branco: base.1 as f32 / 1000.0 }
}

/// a prévia de Ajustar Cor (numa cópia menor, para acompanhar a barra)
fn previa() {
    let Some(p) = a().painel.as_mut() else { return };
    let aj = ajuste_do_painel(p);
    let menor = imagem::reduzir(&a().img, 1400);
    let n = imagem::ajustar(&menor, &aj);
    a().previa = a().rt.clone().and_then(|rt| bitmap_da_imagem(&rt, &n));
    invalidate();
}

fn estimar_depois() {
    unsafe {
        SetTimer(a().hwnd, T_ESTIMA, 350, None);
    }
}

pub fn estimar() {
    unsafe {
        let _ = KillTimer(a().hwnd, T_ESTIMA);
    }
    let Some(p) = a().painel.as_mut().filter(|p| p.tipo == Tipo::Tamanho) else { return };
    let (w, h) = medidas(p);
    let formato = sistema::Formato::da_extensao(&sistema::ext_of(&a().path)).unwrap_or(sistema::Formato::Png);
    let texto = sistema::redimensionar(&a().img, w, h).and_then(|n| sistema::codificar(&n, formato, 0.92, None)).map(|b| bytes_legiveis(b.len() as u64)).unwrap_or_default();
    if let Some(Item::Dado(_, v)) = a().painel.as_mut().and_then(|p| p.item(5)) {
        *v = texto;
    }
    invalidate();
}

/// um controle mudou
fn mudou(id: i32) {
    let Some(p) = a().painel.as_mut() else { return };
    match p.tipo {
        Tipo::Tamanho => {
            let (bw, bh) = p.base;
            let trava = p.marca(4);
            let (w, h) = medidas(p);
            match id {
                1 if trava && w > 0 => p.por_texto(2, &((w as f64 * bh as f64 / bw as f64).round().max(1.0) as u32).to_string()),
                2 if trava && h > 0 => p.por_texto(1, &((h as f64 * bw as f64 / bh as f64).round().max(1.0) as u32).to_string()),
                3 => {
                    let k = p.barra(3) / 100.0;
                    p.por_texto(1, &((bw as f32 * k).round().max(1.0) as u32).to_string());
                    p.por_texto(2, &((bh as f32 * k).round().max(1.0) as u32).to_string());
                }
                _ => {}
            }
            estimar_depois();
        }
        Tipo::Cores => previa(),
        _ => {}
    }
    invalidate();
}

fn botao(id: i32) {
    if id == B_CANCELA {
        fechar();
        return;
    }
    let Some(p) = a().painel.as_mut() else { return };
    match (p.tipo, id) {
        (Tipo::Exportar, B_OK) => {
            let o = doc::OpcoesExport { formato: p.escolha(1), qualidade: p.barra(2) / 100.0, senha: p.texto(3), reduzir: p.marca(4), so_pagina: p.marca(5) };
            fechar();
            doc::exportar(&o);
        }
        (Tipo::Tamanho, B_OK) => {
            let (w, h) = medidas(p);
            fechar();
            if w > 0 && h > 0 && (w, h) != (a().img.w, a().img.h) {
                doc::redimensionar(w, h);
            }
        }
        (Tipo::Cores, B_OK) => {
            let aj = ajuste_do_painel(p);
            fechar();
            if aj != Ajuste::novo() {
                doc::lembrar();
                a().img = std::rc::Rc::new(imagem::ajustar(&a().img, &aj));
                doc::mostrar_imagem();
                invalidate();
            }
        }
        (Tipo::Cores, B_AUTO) => {
            let (lo, hi) = imagem::niveis_automaticos(&a().img);
            p.base = ((lo * 1000.0) as u32, (hi * 1000.0) as u32);
            previa();
        }
        (Tipo::Cores, B_ZERAR) => {
            p.base = (0, 1000);
            for (_, i) in p.itens.iter_mut() {
                if let Item::Barra(_, v, _, _) = i {
                    *v = 0.0;
                }
            }
            previa();
        }
        (Tipo::Ajustes, B_OK) => {
            let (nas, nome, tela, escuro) = (p.marca(1), p.texto(2), p.escolha(3), p.marca(4));
            let mudou_escuro = escuro != a().prefs.pdf_escuro;
            a().prefs.autor_nas_notas = nas;
            a().prefs.autor = nome.trim().to_string();
            a().prefs.tela = tela;
            a().prefs.pdf_escuro = escuro;
            sistema::prefs_gravar();
            fechar();
            if mudou_escuro {
                refazer_bitmaps();
            }
        }
        (Tipo::IrPara, B_OK) => {
            let n: i32 = p.texto(1).trim().parse().unwrap_or(0);
            fechar();
            if n > 0 {
                pular_para(n - 1);
            }
        }
        (Tipo::Info, B_MAPA) => {
            if let Some((lat, lon)) = p.gps {
                let u = format!("https://www.openstreetmap.org/?mlat={lat:.6}&mlon={lon:.6}#map=16/{lat:.6}/{lon:.6}");
                comum::util::shell_open(&u, None);
            }
        }
        (Tipo::Info, B_SEM_GPS) => {
            let path = a().path.clone();
            match std::fs::read(&path).ok().and_then(|b| exif::remover_gps(&b)) {
                Some(b) if sistema::gravar_atomico(&path, &b) => {}
                _ => {
                    message_box(&tr("Não foi possível remover a localização deste arquivo."), &tr("Pré-Visualização"), MB_OK | MB_ICONERROR);
                }
            }
            atualizar_info();
        }
        (Tipo::Info, B_SEM_NOTAS) => {
            if edicao::mudar(|d| {
                let ids: Vec<_> = pdfx::anotacoes(d).iter().map(|n| n.id).collect();
                pdfx::apagar_anotacoes(d, &ids);
                Ok(())
            }) {
                atualizar_info();
            }
        }
        (Tipo::Info, B_SEM_LINKS) => {
            if edicao::mudar(|d| {
                pdfx::apagar_links(d);
                Ok(())
            }) {
                atualizar_info();
            }
        }
        _ => {}
    }
    invalidate();
}

// ------------------------------------------------------------------ mouse e teclado

fn centrado(t: Tipo) -> bool {
    !matches!(t, Tipo::Info | Tipo::Cores)
}

fn ligar_barra(i: usize, x: f32) {
    let Some(p) = a().painel.as_mut() else { return };
    let Some(&(_, r)) = p.rets.iter().find(|x| x.0 == i) else { return };
    let id = p.itens[i].0;
    if let Item::Barra(_, v, min, max) = &mut p.itens[i].1 {
        let f = ((x - r.left - 4.0) / (r.right - r.left - 8.0)).clamp(0.0, 1.0);
        let mut n = (*min + (*max - *min) * f).round();
        // perto do zero gruda nele
        if *min < 0.0 && n.abs() < 4.0 {
            n = 0.0;
        }
        if n != *v {
            *v = n;
            mudou(id);
        }
    }
}

/// true = o clique foi do painel
pub fn clique(x: f32, y: f32) -> bool {
    let Some(p) = a().painel.as_mut() else { return false };
    if !hit(&p.area, x, y) {
        // os painéis do canto deixam mexer no resto
        if centrado(p.tipo) {
            fechar();
            return true;
        }
        return false;
    }
    if hit(&p.fechar, x, y) {
        fechar();
        return true;
    }
    if let Some(id) = p.rets_botoes.iter().find(|b| hit(&b.1, x, y)).map(|b| b.0) {
        botao(id);
        return true;
    }
    if !hit(&p.corpo, x, y) {
        return true;
    }
    let Some((i, r)) = p.rets.iter().find(|b| hit(&b.1, x, y)).copied() else { return true };
    let id = p.itens[i].0;
    match &mut p.itens[i].1 {
        Item::Campo(_, c, _) => {
            p.foco = Some(i);
            c.click(dw(), &a().tf_sub, pt(x, y), app2d::key_down(VK_SHIFT.0));
        }
        Item::Barra(..) => {
            p.arrastando = Some(i);
            ligar_barra(i, x);
            unsafe {
                SetCapture(a().hwnd);
            }
        }
        Item::Marca(_, v) => {
            *v = !*v;
            mudou(id);
        }
        Item::Escolha(_, opcoes, sel) => {
            let itens: Vec<ctxmenu::Item> = opcoes.iter().enumerate().map(|(k, o)| ctxmenu::Item::new(o.clone(), k as i32 + 1).checked(k == *sel)).collect();
            let s = sc();
            let mut q = POINT { x: (r.left * s) as i32, y: (r.bottom * s) as i32 };
            unsafe {
                let _ = ClientToScreen(a().hwnd, &mut q);
            }
            let k = ctxmenu::show_items(a().hwnd, q, &itens);
            if k > 0 {
                if let Some(Item::Escolha(_, _, sel)) = a().painel.as_mut().and_then(|p| p.item(id)) {
                    *sel = k as usize - 1;
                }
                mudou(id);
            }
        }
        _ => {}
    }
    invalidate();
    true
}

pub fn arrastou(x: f32) -> bool {
    match a().painel.as_ref().and_then(|p| p.arrastando) {
        Some(i) => {
            ligar_barra(i, x);
            true
        }
        None => false,
    }
}
pub fn soltou() {
    if let Some(p) = a().painel.as_mut() {
        p.arrastando = None;
    }
}
pub fn roda(x: f32, y: f32, d: f32) -> bool {
    let Some(p) = a().painel.as_mut() else { return false };
    if !hit(&p.area, x, y) {
        return false;
    }
    p.scroll = (p.scroll - d * 48.0).clamp(0.0, (p.altura - (p.corpo.bottom - p.corpo.top)).max(0.0));
    invalidate();
    true
}

/// true = a tecla foi do painel
pub fn tecla(k: u16) -> bool {
    let Some(p) = a().painel.as_mut() else { return false };
    if k == VK_ESCAPE.0 {
        fechar();
        return true;
    }
    if k == VK_RETURN.0 {
        if let Some(id) = p.botoes.iter().find(|b| b.1 == B_OK).map(|b| b.1) {
            botao(id);
        }
        return true;
    }
    if k == VK_TAB.0 {
        let campos: Vec<usize> = (0..p.itens.len()).filter(|&i| matches!(p.itens[i].1, Item::Campo(..))).collect();
        if !campos.is_empty() {
            let atual = p.foco.and_then(|f| campos.iter().position(|&c| c == f));
            let n = campos[atual.map(|a| (a + 1) % campos.len()).unwrap_or(0)];
            p.foco = Some(n);
            if let Item::Campo(_, c, _) = &mut p.itens[n].1 {
                let l = c.text.len() as i32;
                c.select(0, l);
            }
            invalidate();
        }
        return true;
    }
    let ctrl = app2d::key_down(VK_CONTROL.0);
    if let Some(i) = p.foco {
        let id = p.itens[i].0;
        if let Item::Campo(_, c, _) = &mut p.itens[i].1 {
            let antes = c.text.clone();
            if c.on_key(k, app2d::key_down(VK_SHIFT.0), ctrl) {
                if c.text != antes {
                    mudou(id);
                }
                invalidate();
                return true;
            }
        }
    }
    // com um painel do meio aberto as teclas não vão para o documento
    centrado(a().painel.as_ref().map(|p| p.tipo).unwrap_or(Tipo::Info))
}

pub fn letra(c: u16) -> bool {
    let Some(p) = a().painel.as_mut() else { return false };
    if let Some(i) = p.foco {
        let id = p.itens[i].0;
        if let Item::Campo(_, campo, _) = &mut p.itens[i].1 {
            let antes = campo.text.clone();
            campo.on_char(c);
            if campo.text != antes {
                mudou(id);
                invalidate();
            }
            return true;
        }
    }
    centrado(p.tipo)
}

// ------------------------------------------------------------------ desenho

fn altura_de(i: &Item, larg: f32, tf: &IDWriteTextFormat) -> f32 {
    match i {
        Item::Nota(t) => altura_do_texto(t, tf, larg) + 10.0,
        Item::Dado(_, v) => altura_do_texto(v, tf, larg).max(16.0) + 24.0,
        Item::Campo(..) => 50.0,
        Item::Barra(..) => 42.0,
        Item::Escolha(..) => 50.0,
        Item::Marca(..) => 28.0,
    }
}

pub fn pintar(rt: &ID2D1RenderTarget, br: &ID2D1SolidColorBrush, dark: bool, wd: f32) {
    let Some(p) = a().painel.as_mut() else { return };
    let (_, vh) = view_size();
    let topo = a().tb;
    let meio = centrado(p.tipo);
    let pw = if meio { 380.0f32 } else { 300.0 }.min(wd - 24.0);
    let larg = pw - 36.0;
    let tf = a().tf_corpo.clone();
    // os botões em fileiras, da direita para a esquerda
    let mut fileiras: Vec<Vec<(String, i32, f32)>> = Vec::new();
    let mut soma = larg + 1.0;
    for (t, id) in &p.botoes {
        let w_ = (app2d::text_w(&a().tf_thumb, t) + 26.0).max(76.0);
        if soma + w_ > larg {
            fileiras.push(Vec::new());
            soma = 0.0;
        }
        soma += w_ + 8.0;
        fileiras.last_mut().unwrap().push((t.clone(), *id, w_));
    }
    let rodape = if fileiras.is_empty() { 8.0 } else { fileiras.len() as f32 * 36.0 + 12.0 };
    let alturas: Vec<f32> = p.itens.iter().map(|(_, i)| altura_de(i, larg, &tf)).collect();
    p.altura = alturas.iter().sum::<f32>() + 4.0;
    let ph = (p.altura + 44.0 + rodape).min(vh - 16.0).max(120.0);
    let x = if meio { side_w() + (wd - side_w() - pw) / 2.0 } else { wd - pw - 10.0 };
    let y = if meio { topo + ((vh - ph) / 2.0).max(8.0) } else { topo + 8.0 };
    let area = rf(x, y, x + pw, y + ph);
    p.area = area;
    unsafe {
        cartao(rt, br, dark, area);
        let tinta = |al: f32| c2(dark, col(1.0, 1.0, 1.0, al), col(0.0, 0.0, 0.0, al));
        br.SetColor(&tinta(0.92));
        txt(rt, br, &p.titulo, &a().tf_title, rf(area.left + 18.0, area.top + 10.0, area.right - 44.0, area.top + 36.0), true);
        p.fechar = rf(area.right - 38.0, area.top + 8.0, area.right - 10.0, area.top + 36.0);
        br.SetColor(&tinta(0.55));
        glyph(rt, br, 0xE711, p.fechar);
        let corpo = rf(area.left, area.top + 42.0, area.right, area.bottom - rodape);
        p.corpo = corpo;
        p.scroll = p.scroll.clamp(0.0, (p.altura - (corpo.bottom - corpo.top)).max(0.0));
        rt.PushAxisAlignedClip(&corpo, D2D1_ANTIALIAS_MODE_ALIASED);
        p.rets.clear();
        let mut cy = corpo.top - p.scroll;
        let (l, r) = (area.left + 18.0, area.right - 18.0);
        let foco = p.foco;
        for (i, (_, item)) in p.itens.iter_mut().enumerate() {
            let h = alturas[i];
            match item {
                Item::Nota(t) => {
                    br.SetColor(&tinta(0.6));
                    txt_quebrado(rt, br, t, &tf, rf(l, cy, r, cy + h));
                }
                Item::Dado(k, v) => {
                    br.SetColor(&tinta(0.5));
                    txt(rt, br, k, &a().tf_sub, rf(l, cy, r, cy + 16.0), true);
                    br.SetColor(&tinta(0.9));
                    txt_quebrado(rt, br, v, &tf, rf(l, cy + 17.0, r, cy + h));
                }
                Item::Campo(k, c, senha) => {
                    br.SetColor(&tinta(0.6));
                    txt(rt, br, k, &a().tf_sub, rf(l, cy, r, cy + 16.0), true);
                    let caixa = rf(l, cy + 18.0, r, cy + 44.0);
                    br.SetColor(&c2(dark, col(0.12, 0.12, 0.13, 1.0), col(1.0, 1.0, 1.0, 1.0)));
                    rt.FillRoundedRectangle(&rr(caixa, 6.0, 6.0), br);
                    br.SetColor(&if foco == Some(i) { col(0.0, 0.48, 1.0, 0.9) } else { tinta(0.18) });
                    rt.DrawRoundedRectangle(&rr(caixa, 6.0, 6.0), br, if foco == Some(i) { 2.0 } else { 1.0 }, None);
                    if let (Some(t_), Some(sel)) = (brush(rt, tinta(0.9)), brush(rt, col(0.0, 0.48, 1.0, 0.35))) {
                        let dentro = rf(caixa.left + 8.0, caixa.top + 4.0, caixa.right - 8.0, caixa.bottom - 4.0);
                        let tf_ = a().tf_sub.clone();
                        if *senha {
                            // bolinhas no lugar das letras
                            let mut m = c.clone();
                            m.text = vec![0x2022; c.text.len()];
                            m.draw(rt, dw(), &tf_, dentro, &t_, &sel, &t_, foco == Some(i), false);
                            (c.scroll_x, c.last_rect, c.last_offset) = (m.scroll_x, m.last_rect, m.last_offset);
                        } else {
                            c.draw(rt, dw(), &tf_, dentro, &t_, &sel, &t_, foco == Some(i), false);
                        }
                    }
                    p.rets.push((i, caixa));
                }
                Item::Barra(k, v, min, max) => {
                    br.SetColor(&tinta(0.7));
                    txt(rt, br, k, &a().tf_sub, rf(l, cy, r - 44.0, cy + 16.0), true);
                    txt(rt, br, &format!("{:.0}", *v), &a().tf_thumb, rf(r - 44.0, cy, r, cy + 16.0), false);
                    let trilho = rf(l, cy + 18.0, r, cy + 36.0);
                    let meio_y = cy + 27.0;
                    br.SetColor(&tinta(0.18));
                    rt.FillRoundedRectangle(&rr(rf(l + 4.0, meio_y - 2.0, r - 4.0, meio_y + 2.0), 2.0, 2.0), br);
                    let px = |v: f32| l + 8.0 + (r - l - 16.0) * ((v - *min) / (*max - *min).max(1e-3)).clamp(0.0, 1.0);
                    let (de, ate) = (px(0.0f32.clamp(*min, *max)), px(*v));
                    br.SetColor(&col(0.0, 0.48, 1.0, 1.0));
                    rt.FillRectangle(&rf(de.min(ate), meio_y - 2.0, de.max(ate), meio_y + 2.0), br);
                    br.SetColor(&col(1.0, 1.0, 1.0, 1.0));
                    rt.FillEllipse(&ell(pt(ate, meio_y), 7.5, 7.5), br);
                    br.SetColor(&col(0.0, 0.0, 0.0, 0.3));
                    rt.DrawEllipse(&ell(pt(ate, meio_y), 7.5, 7.5), br, 0.8, None);
                    p.rets.push((i, trilho));
                }
                Item::Escolha(k, opcoes, sel) => {
                    br.SetColor(&tinta(0.6));
                    txt(rt, br, k, &a().tf_sub, rf(l, cy, r, cy + 16.0), true);
                    let caixa = rf(l, cy + 18.0, r, cy + 44.0);
                    br.SetColor(&tinta(0.08));
                    rt.FillRoundedRectangle(&rr(caixa, 6.0, 6.0), br);
                    br.SetColor(&tinta(0.9));
                    txt(rt, br, opcoes.get(*sel).map(String::as_str).unwrap_or(""), &a().tf_sub, rf(caixa.left + 10.0, caixa.top, caixa.right - 26.0, caixa.bottom), true);
                    glyph(rt, br, 0xE70D, rf(caixa.right - 26.0, caixa.top, caixa.right - 4.0, caixa.bottom));
                    p.rets.push((i, caixa));
                }
                Item::Marca(k, v) => {
                    let caixa = rf(l, cy + 5.0, l + 16.0, cy + 21.0);
                    br.SetColor(&if *v { col(0.0, 0.48, 1.0, 1.0) } else { tinta(0.12) });
                    rt.FillRoundedRectangle(&rr(caixa, 4.0, 4.0), br);
                    if *v {
                        br.SetColor(&col(1.0, 1.0, 1.0, 1.0));
                        rt.DrawLine(pt(l + 3.5, cy + 13.5), pt(l + 6.8, cy + 17.0), br, 1.8, None);
                        rt.DrawLine(pt(l + 6.8, cy + 17.0), pt(l + 12.5, cy + 9.0), br, 1.8, None);
                    }
                    br.SetColor(&tinta(0.9));
                    txt(rt, br, k, &a().tf_sub, rf(l + 24.0, cy, r, cy + 26.0), true);
                    p.rets.push((i, rf(l, cy, r, cy + 26.0)));
                }
            }
            cy += h;
        }
        rt.PopAxisAlignedClip();
        p.rets_botoes.clear();
        let mut by = area.bottom - rodape + 6.0;
        for f in &fileiras {
            let mut bx = area.right - 14.0;
            for (t, id, w_) in f.iter().rev() {
                let b = rf(bx - w_, by, bx, by + 28.0);
                br.SetColor(&if *id == B_OK { col(0.04, 0.52, 1.0, 1.0) } else { tinta(0.1) });
                rt.FillRoundedRectangle(&rr(b, 7.0, 7.0), br);
                br.SetColor(&if *id == B_OK { col(1.0, 1.0, 1.0, 1.0) } else { tinta(0.9) });
                txt(rt, br, t, &a().tf_thumb, b, false);
                p.rets_botoes.push((*id, b));
                bx -= w_ + 8.0;
            }
            by += 36.0;
        }
    }
}
