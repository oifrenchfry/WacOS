//! O documento aberto: abrir (arquivo, vários, pasta), desfazer e refazer, salvar (a marcação entra no arquivo),
//! versões anteriores, exportar e as operações na imagem inteira.

use std::rc::Rc;

use super::*;
use imagem::Img;
use sistema::{codificar, gravar_atomico, temporario, Formato};

fn avisar(msg: &str) {
    message_box(&tr(msg), &tr("Pré-Visualização"), MB_OK | MB_ICONERROR);
}

// ------------------------------------------------------------------ desfazer

#[derive(Clone)]
struct Estado {
    anns: Vec<Ann>,
    img: Rc<Img>,
    /// a cópia do PDF com as mudanças de página (None = o arquivo do disco)
    copia: Option<String>,
    versao: u64,
}

#[derive(Default)]
pub struct Historico {
    desfazer: Vec<Estado>,
    refazer: Vec<Estado>,
    versao: u64,
    salva: u64,
    proxima: u64,
}

fn estado() -> Estado {
    Estado { anns: a().anns.clone(), img: a().img.clone(), copia: edicao::copia(), versao: a().hist.versao }
}

/// antes de qualquer mudança: guarda como está para o Ctrl+Z
pub fn lembrar() {
    let e = estado();
    let h = &mut a().hist;
    h.desfazer.push(e);
    h.refazer.clear();
    h.proxima += 1;
    h.versao = h.proxima;
    // os passos de imagem grande pesam: no máximo 60 passos e ~600 MB de pixels diferentes
    let mut total = 0usize;
    let mut anterior = std::ptr::null::<Img>();
    let mut manter = 0;
    for e in h.desfazer.iter().rev().take(60) {
        let p = Rc::as_ptr(&e.img);
        if p != anterior {
            total += e.img.px.len();
            anterior = p;
        }
        if total > 600 << 20 && manter > 0 {
            break;
        }
        manter += 1;
    }
    let n = h.desfazer.len();
    h.desfazer.drain(..n - manter);
}

fn aplicar(e: Estado) {
    let mudou_img = !Rc::ptr_eq(&a().img, &e.img);
    a().anns = e.anns;
    a().hist.versao = e.versao;
    a().sel = None;
    a().selecao = None;
    if mudou_img {
        a().img = e.img;
        mostrar_imagem();
    }
    edicao::usar_copia(e.copia);
    invalidate();
}

pub fn desfazer() {
    commit_edicoes();
    let Some(e) = a().hist.desfazer.pop() else { return };
    let atual = estado();
    a().hist.refazer.push(atual);
    aplicar(e);
}

pub fn refazer() {
    commit_edicoes();
    let Some(e) = a().hist.refazer.pop() else { return };
    let atual = estado();
    a().hist.desfazer.push(atual);
    aplicar(e);
}

pub fn pode_desfazer() -> bool {
    !a().hist.desfazer.is_empty()
}
pub fn pode_refazer() -> bool {
    !a().hist.refazer.is_empty()
}

pub fn sujo() -> bool {
    a().hist.versao != a().hist.salva
}
fn salvo() {
    a().hist.salva = a().hist.versao;
}

/// textos e campos ainda abertos entram no documento
pub fn commit_edicoes() {
    marca::commit_text();
    edicao::commit();
}

/// a marcação ou as mudanças ainda não salvas: pergunta antes de trocar de arquivo ou fechar. false = ficar neste
pub fn pode_largar() -> bool {
    commit_edicoes();
    if !sujo() {
        return true;
    }
    match message_box(&tr("Salvar as alterações antes de fechar?"), &tr("Pré-Visualização"), MB_YESNOCANCEL | MB_ICONWARNING) {
        IDCANCEL => false,
        IDYES => {
            salvar();
            !sujo()
        }
        _ => true,
    }
}

// ------------------------------------------------------------------ abrir

/// esquece o documento anterior
fn limpar() {
    gif_para();
    edicao::novo_documento();
    let a = a();
    a.pages.clear();
    a.error.clear();
    a.gen += 1;
    a.fit = true;
    a.sx = 0.0;
    a.sy = 0.0;
    a.pg = 0;
    a.pdf = false;
    a.anns.clear();
    a.img = Rc::new(Img::default());
    a.hist = Historico::default();
    a.sel = None;
    a.selecao = None;
    a.voltar.clear();
    a.avancar.clear();
    a.links.clear();
    a.thumb_scroll = 0.0;
    a.marcados.clear();
    a.painel = None;
    a.previa = None;
    a.mascara = None;
    a.drawing = false;
    a.ocr = false;
    busca::novo_documento();
    lateral::novo_documento();
    // o PDF anterior não precisa mais ficar aberto no desenhista
    render::abrir(String::new(), a.gen);
}

pub fn set_title() {
    let n = if a().path.is_empty() {
        tr(if a().pages.is_empty() { "Pré-Visualização" } else { "Sem título" })
    } else {
        sistema::file_name(&a().path)
    };
    let t = wz(&n);
    unsafe {
        let _ = SetWindowTextW(a().hwnd, pc(&t));
    }
}

/// os arquivos que a Pré-Visualização abre numa pasta, na ordem do Explorer
fn da_pasta(pasta: &std::path::Path, com_pdf: bool) -> Vec<String> {
    let Ok(rd) = std::fs::read_dir(pasta) else { return Vec::new() };
    let mut v: Vec<String> = rd
        .flatten()
        .filter(|e| e.file_type().map(|t| t.is_file()).unwrap_or(false))
        .map(|e| e.path().to_string_lossy().to_string())
        .filter(|p| sistema::is_image(p) || (com_pdf && sistema::is_pdf(p)))
        .collect();
    v.sort_by(|x, y| {
        let (wx, wy) = (wz(x), wz(y));
        unsafe { StrCmpLogicalW(pc(&wx), pc(&wy)).cmp(&0) }
    });
    v
}

/// um ou vários arquivos (e pastas), todos na mesma janela
pub fn abrir_varios(caminhos: &[String]) {
    let mut v = Vec::new();
    for c in caminhos {
        let p = std::path::Path::new(c);
        if p.is_dir() {
            v.extend(da_pasta(p, true));
        } else if sistema::is_image(c) || sistema::is_pdf(c) {
            v.push(c.clone());
        }
    }
    let Some(primeiro) = v.first().cloned() else {
        if let [um] = caminhos {
            open(um);
        }
        return;
    };
    if !pode_largar() {
        return;
    }
    a().colecao = v.len() > 1;
    a().list = if v.len() > 1 { v } else { Vec::new() };
    carregar(&primeiro);
}

/// abre um arquivo (quem chama já perguntou pelas mudanças com `pode_largar`)
pub fn open(path: &str) {
    if std::path::Path::new(path).is_dir() {
        abrir_varios(&[path.to_string()]);
        return;
    }
    // vídeo ou música (Discord: um .mp4 abria aqui com "Não foi possível abrir"): vai para o QuickTime/Música
    if a().foto.is_none() && !sistema::is_pdf(path) && !sistema::is_image(path) && comum::nomes::abrir_no_app_mac_sempre(path) {
        return;
    }
    a().colecao = false;
    carregar(path);
}

/// abre sem mexer na coleção (o clique numa miniatura dela)
pub fn carregar(path: &str) {
    limpar();
    a().path = path.to_string();
    a().pdf = sistema::is_pdf(path);
    set_title();
    if a().pdf {
        render::abrir(path.to_string(), a().gen);
    } else {
        let bytes = std::fs::read(path).ok();
        match bytes.as_deref().and_then(sistema::decodificar) {
            Some(img) => {
                a().img = Rc::new(img);
                mostrar_imagem();
                if sistema::ext_of(path) == "gif" {
                    iniciar_gif(bytes.unwrap_or_default());
                }
            }
            None => a().error = tr("Não foi possível abrir este arquivo."),
        }
    }
    if a().foto.is_none() {
        let p = wz(path);
        unsafe { SHAddToRecentDocs(SHARD_PATHW.0 as u32, Some(p.as_ptr() as *const c_void)) };
    }
    invalidate();
}

/// Novo a partir da Área de Transferência
pub fn novo_da_area() {
    let Some(img) = sistema::colar_imagem() else {
        message_box(&tr("Não há imagem na área de transferência."), &tr("Pré-Visualização"), MB_OK | MB_ICONINFORMATION);
        return;
    };
    if !pode_largar() {
        return;
    }
    limpar();
    a().colecao = false;
    a().list.clear();
    a().path.clear();
    a().img = Rc::new(img);
    mostrar_imagem();
    // ainda não está em arquivo nenhum: fechar pergunta
    a().hist.salva = u64::MAX;
    set_title();
    invalidate();
}

/// a página única de uma imagem passa a mostrar `a().img`
pub fn mostrar_imagem() {
    gif_para();
    let (w, h) = (a().img.w as f32, a().img.h as f32);
    if a().pdf || w == 0.0 {
        return;
    }
    let img = a().img.clone();
    let bmp = a().rt.clone().and_then(|rt| bitmap_da_imagem(&rt, &img));
    a().pages = vec![Page { w, h, bmp, ..Default::default() }];
    busca::esquecer();
    clamp_scroll();
}

// ------------------------------------------------------------------ salvar

/// o caminho tem um formato que dá para regravar por cima
fn formato_do_arquivo() -> Option<Formato> {
    let p = &a().path;
    if p.is_empty() || GIF.get().is_some() {
        return None;
    }
    // HEIC depende de um codificador que nem todo Windows tem: vira "Salvar como"
    Formato::da_extensao(&sistema::ext_of(p)).filter(|&f| f != Formato::Heic)
}

pub fn salvar() {
    commit_edicoes();
    if a().pages.is_empty() {
        return;
    }
    if a().pdf {
        salvar_pdf();
        return;
    }
    let Some(f) = formato_do_arquivo() else {
        painel::exportar();
        return;
    };
    if !sujo() {
        return;
    }
    let Some(out) = achatar() else { return };
    if matches!(f, Formato::Jpeg | Formato::Bmp) && !out.opaca() {
        salvar_transparente(out, f);
        return;
    }
    let original = std::fs::read(&a().path).ok();
    let Some(b) = codificar(&out, f, 0.92, original.as_deref()) else {
        avisar("Não foi possível salvar o arquivo.");
        return;
    };
    let alvo = a().path.clone();
    guardar_versao(&alvo);
    if !gravar_atomico(&alvo, &b) {
        avisar("Não foi possível salvar o arquivo.");
        return;
    }
    a().img = Rc::new(out);
    a().anns.clear();
    a().sel = None;
    mostrar_imagem();
    salvo();
    invalidate();
}

/// a transparência não cabe no formato do arquivo: pergunta se grava uma cópia em PNG
fn salvar_transparente(out: Img, f: Formato) {
    let r = message_box(&tr("Este formato não guarda transparência. Salvar uma cópia em PNG?"), &tr("Pré-Visualização"), MB_YESNOCANCEL | MB_ICONWARNING);
    if r == IDCANCEL {
        return;
    }
    let (destino, b) = if r == IDYES {
        let base = std::path::Path::new(&a().path).with_extension("");
        let base = base.to_string_lossy();
        let mut d = format!("{base}.png");
        let mut n = 2;
        while std::path::Path::new(&d).exists() {
            d = format!("{base} {n}.png");
            n += 1;
        }
        (d, codificar(&out, Formato::Png, 1.0, None))
    } else {
        let d = a().path.clone();
        guardar_versao(&d);
        (d, codificar(&out, f, 0.92, std::fs::read(&a().path).ok().as_deref()))
    };
    if !b.is_some_and(|b| gravar_atomico(&destino, &b)) {
        avisar("Não foi possível salvar o arquivo.");
        return;
    }
    a().path = destino;
    a().img = Rc::new(out);
    a().anns.clear();
    a().sel = None;
    mostrar_imagem();
    set_title();
    salvo();
    invalidate();
}

/// grava o PDF da tela, com a marcação dentro, em `destino`
pub fn gravar_pdf(destino: &str, senha: Option<&str>, reduzir: bool) -> std::result::Result<(), String> {
    let base = edicao::arquivo();
    let tmp = format!("{destino}.tmp");
    let e = |x: &dyn std::fmt::Display| x.to_string();
    if a().anns.is_empty() && senha.is_none() && !reduzir {
        std::fs::copy(&base, &tmp).map_err(|x| e(&x))?;
    } else {
        let mut d = paginas::abrir(std::path::Path::new(&base))?;
        let (ocultas, outras): (Vec<Ann>, Vec<Ann>) = a().anns.clone().into_iter().partition(|an| an.tool == T_REDACT);
        let autor = if a().prefs.autor_nas_notas { a().prefs.autor.clone() } else { String::new() };
        let marcas = marca::para_pdf(&outras);
        let mut paginas_: Vec<usize> = ocultas.iter().map(|an| an.page as usize).collect();
        paginas_.sort_unstable();
        paginas_.dedup();
        if !paginas_.is_empty() {
            // a página vira uma foto dela, já com as tarjas; o que estava fora delas continua anotação
            paginas::achatar(&mut d);
            let mut sem = d.clone();
            let mut ficam = Vec::new();
            for &i in &paginas_ {
                let (w, h) = a().pages.get(i).map(|p| (p.w.max(1.0), p.h.max(1.0))).unwrap_or((1.0, 1.0));
                let tarjas: Vec<[f32; 4]> = ocultas.iter().filter(|an| an.page as usize == i && an.pts.len() >= 2).map(|an| [an.pts[0].x / w, an.pts[0].y / h, an.pts[1].x / w, an.pts[1].y / h]).collect();
                let f = pdfx::fora_das_tarjas(&d, i, &tarjas);
                pdfx::esconder_anotacoes(&mut sem, i, &f);
                ficam.push(f);
            }
            let t = temporario("ocultar.pdf");
            sem.save(&t).map_err(|x| e(&x))?;
            let fotos = render::desenhar(&t.to_string_lossy(), &paginas_, 220.0);
            let _ = std::fs::remove_file(&t);
            if fotos.len() != paginas_.len() {
                return Err("desenhar".into());
            }
            for ((i, mut img), f) in fotos.into_iter().zip(ficam) {
                let escala = img.w as f32 / a().pages.get(i).map(|p| p.w).unwrap_or(1.0).max(1.0);
                for an in ocultas.iter().filter(|an| an.page as usize == i && an.pts.len() >= 2) {
                    marca::tarja(&mut img, an.pts[0], an.pts[1], escala);
                }
                let jpeg = codificar(&img, Formato::Jpeg, 0.9, None).ok_or("jpeg")?;
                pdfx::ocultar(&mut d, i, jpeg, img.w, img.h, &f)?;
            }
        }
        pdfx::anotar(&mut d, &marcas, &autor, &marca::agora_pdf())?;
        if reduzir {
            pdfx::reduzir(&mut d, |jpeg| {
                let img = sistema::decodificar(jpeg)?;
                let k = (1600.0 / img.w.max(img.h) as f32).min(1.0);
                let menor = sistema::redimensionar(&img, ((img.w as f32 * k) as u32).max(1), ((img.h as f32 * k) as u32).max(1))?;
                Some((codificar(&menor, Formato::Jpeg, 0.6, None)?, menor.w, menor.h))
            });
        }
        if let Some(s) = senha {
            let mut chave = [0u8; 32];
            if unsafe { BCryptGenRandom(None, &mut chave, BCRYPT_USE_SYSTEM_PREFERRED_RNG) }.is_err() {
                return Err("rng".into());
            }
            pdfx::proteger(&mut d, s, &chave)?;
        }
        d.save(&tmp).map_err(|x| e(&x))?;
    }
    // o desenhista abre o arquivo por pouco tempo: algumas tentativas bastam
    if (0..20).any(|_| std::fs::rename(&tmp, destino).is_ok() || { std::thread::sleep(std::time::Duration::from_millis(50)); false }) {
        Ok(())
    } else {
        let _ = std::fs::remove_file(&tmp);
        Err("renomear".into())
    }
}

fn erro_de_pdf(x: &str) {
    avisar(if x == "cifrado" || !edicao::senha().is_empty() { "PDFs com senha podem ser vistos, mas não alterados." } else { "Não foi possível salvar o PDF." });
    eprintln!("salvar o PDF: {x}");
}

fn salvar_pdf() {
    if !sujo() {
        return;
    }
    let alvo = a().path.clone();
    guardar_versao(&alvo);
    // o Ctrl+Z depois de salvar precisa do arquivo como era
    a().hist.proxima += 1;
    let antes = temporario(&format!("antes-{}.pdf", a().hist.proxima));
    let _ = std::fs::copy(&alvo, &antes);
    if let Err(x) = gravar_pdf(&alvo, None, false) {
        erro_de_pdf(&x);
        return;
    }
    let antes = antes.to_string_lossy().into_owned();
    edicao::guardar_copia(antes.clone());
    let h = &mut a().hist;
    for e in h.desfazer.iter_mut().chain(h.refazer.iter_mut()) {
        e.copia.get_or_insert_with(|| antes.clone());
    }
    a().anns.clear();
    a().sel = None;
    edicao::recarregar(None);
    salvo();
}

// ------------------------------------------------------------------ versões

fn pasta_de_versoes(caminho: &str) -> std::path::PathBuf {
    // FNV-1a do caminho: uma pasta por arquivo
    let h = caminho.to_lowercase().bytes().fold(0xcbf29ce484222325u64, |h, b| (h ^ b as u64).wrapping_mul(0x100000001b3));
    data_path("preview_versoes").join(format!("{h:016x}"))
}

fn guardar_versao(caminho: &str) {
    let d = pasta_de_versoes(caminho);
    if std::fs::create_dir_all(&d).is_err() {
        return;
    }
    let _ = std::fs::copy(caminho, d.join(format!("{}.{}", comum::util::agora_unix(), sistema::ext_of(caminho))));
    let v = versoes(caminho);
    for (p, _) in v.iter().skip(10) {
        let _ = std::fs::remove_file(p);
    }
}

/// as versões guardadas, da mais nova para a mais velha: (arquivo, quando)
pub fn versoes(caminho: &str) -> Vec<(String, i64)> {
    let mut v: Vec<(String, i64)> = std::fs::read_dir(pasta_de_versoes(caminho))
        .map(|rd| {
            rd.flatten()
                .filter_map(|e| {
                    let p = e.path();
                    let t = p.file_stem()?.to_str()?.parse().ok()?;
                    Some((p.to_string_lossy().into_owned(), t))
                })
                .collect()
        })
        .unwrap_or_default();
    v.sort_by_key(|x| -x.1);
    v
}

pub fn reverter(versao: &str) {
    commit_edicoes();
    if a().pdf {
        let t = temporario(&format!("versao-{}.pdf", a().hist.proxima));
        if std::fs::copy(versao, &t).is_err() {
            return;
        }
        lembrar();
        a().anns.clear();
        edicao::usar_copia(Some(t.to_string_lossy().into_owned()));
    } else {
        let Some(img) = sistema::ler_imagem(versao) else { return };
        lembrar();
        a().anns.clear();
        a().img = Rc::new(img);
        mostrar_imagem();
    }
    a().sel = None;
    invalidate();
}

// ------------------------------------------------------------------ exportar

pub const FORMATOS: [Formato; 6] = [Formato::Jpeg, Formato::Png, Formato::Tiff, Formato::Bmp, Formato::Gif, Formato::Heic];

pub struct OpcoesExport {
    /// EXPORTAR_PDF ou 1 + índice em FORMATOS
    pub formato: usize,
    pub qualidade: f32,
    pub senha: String,
    pub reduzir: bool,
    pub so_pagina: bool,
}

/// a imagem (já com a marcação) como página de um PDF
fn pagina_pdf(d: &mut lopdf::Document, img: &Img, original: Option<&[u8]>, qualidade: f32) -> std::result::Result<(), String> {
    // 96 pontos de imagem por polegada, como o Windows mostra
    let (w, h) = (img.w as f32 * 0.75, img.h as f32 * 0.75);
    if let Some(b) = original {
        // o JPEG que não mudou entra como está, sem perder qualidade
        return pdfx::pagina_de_imagem(d, pdfx::Dados::Jpeg(b, false), img.w, img.h, w, h);
    }
    if img.opaca() {
        let j = codificar(img, Formato::Jpeg, qualidade, None).ok_or("jpeg")?;
        pdfx::pagina_de_imagem(d, pdfx::Dados::Jpeg(&j, false), img.w, img.h, w, h)
    } else {
        pdfx::pagina_de_imagem(d, pdfx::Dados::Bgra(&img.px), img.w, img.h, w, h)
    }
}

/// o JPEG RGB em pé pode ir para o PDF byte a byte
fn jpeg_intacto(caminho: &str, img: &Img) -> Option<Vec<u8>> {
    if !matches!(sistema::ext_of(caminho).as_str(), "jpg" | "jpeg") {
        return None;
    }
    let b = std::fs::read(caminho).ok()?;
    // em pé e de 3 canais (o SOF diz)
    let em_pe = exif::ler(&b).map(|x| x.orientacao <= 1).unwrap_or(true);
    let i = b.windows(2).position(|w| w[0] == 0xFF && matches!(w[1], 0xC0 | 0xC1 | 0xC2))?;
    let tres = b.get(i + 9) == Some(&3);
    let mesmo = b.get(i + 5..i + 9).is_some_and(|s| u16::from_be_bytes([s[0], s[1]]) as u32 == img.h && u16::from_be_bytes([s[2], s[3]]) as u32 == img.w);
    (em_pe && tres && mesmo).then_some(b)
}

/// várias imagens num PDF só (as selecionadas da coleção)
fn pdf_das_imagens(arquivos: &[String], destino: &str, o: &OpcoesExport) -> std::result::Result<(), String> {
    let mut d = pdfx::novo();
    for p in arquivos {
        let atual = p == &a().path && !a().pdf;
        let img = if atual { achatar() } else { sistema::ler_imagem(p) };
        let Some(img) = img else { continue };
        let original = if atual && sujo() { None } else { jpeg_intacto(p, &img) };
        pagina_pdf(&mut d, &img, original.as_deref().filter(|_| !o.reduzir), o.qualidade)?;
    }
    if d.get_pages().is_empty() {
        return Err("vazio".into());
    }
    if !o.senha.is_empty() {
        let mut chave = [0u8; 32];
        if unsafe { BCryptGenRandom(None, &mut chave, BCRYPT_USE_SYSTEM_PREFERRED_RNG) }.is_err() {
            return Err("rng".into());
        }
        pdfx::proteger(&mut d, &o.senha, &chave)?;
    }
    d.save(destino).map(|_| ()).map_err(|x| x.to_string())
}

/// as páginas do PDF como imagens, já com a marcação
fn paginas_como_imagem(quais: &[usize], ppp: f32) -> Vec<(usize, Img)> {
    let t = temporario("exportar.pdf");
    let caminho = if a().anns.is_empty() {
        edicao::arquivo()
    } else {
        if let Err(x) = gravar_pdf(&t.to_string_lossy(), None, false) {
            erro_de_pdf(&x);
            return Vec::new();
        }
        t.to_string_lossy().into_owned()
    };
    let v = render::desenhar(&caminho, quais, ppp);
    let _ = std::fs::remove_file(t);
    v
}

/// os arquivos das miniaturas selecionadas numa coleção (ou o da tela)
pub fn escolhidos() -> Vec<String> {
    if a().colecao && a().marcados.len() > 1 {
        a().marcados.iter().filter_map(|&i| a().list.get(i).cloned()).collect()
    } else {
        vec![a().path.clone()]
    }
}

pub fn exportar(o: &OpcoesExport) {
    commit_edicoes();
    if a().pages.is_empty() {
        return;
    }
    let formato = (o.formato > 0).then(|| FORMATOS[(o.formato - 1).min(FORMATOS.len() - 1)]);
    let (rotulo, ext) = match formato {
        None => ("PDF", "pdf"),
        Some(f) => (f.nome(), f.extensao()),
    };
    let atual = if a().path.is_empty() { tr("Sem título") } else { sistema::sem_extensao(&a().path) };
    let mut nome = atual;
    if a().pdf && o.so_pagina {
        nome += &format!(" - {}", current_page() + 1);
    }
    if !a().path.is_empty() && sistema::ext_of(&a().path) == ext {
        nome += &tr(" (editado)");
    }
    let filtro = format!("*.{ext}");
    let Some(mut destino) = pick_file(true, &[(rotulo, &filtro)], Some(ext), Some(&nome)) else { return };
    if sistema::ext_of(&destino) != ext && !(ext == "jpg" && sistema::ext_of(&destino) == "jpeg") {
        destino = format!("{destino}.{ext}");
    }
    let pagina = current_page();
    let ok = match formato {
        None if a().pdf => {
            let senha = (!o.senha.is_empty()).then_some(o.senha.as_str());
            if o.so_pagina {
                let t = temporario("pagina.pdf");
                gravar_pdf(&t.to_string_lossy(), None, o.reduzir)
                    .and_then(|_| paginas::abrir(&t))
                    .and_then(|d| pdfx::extrair(&d, &[pagina]))
                    .and_then(|mut d| {
                        if let Some(s) = senha {
                            pdfx::proteger(&mut d, s, &[7u8.wrapping_add(comum::util::agora_unix() as u8); 32])?;
                        }
                        d.save(&destino).map(|_| ()).map_err(|x| x.to_string())
                    })
            } else {
                gravar_pdf(&destino, senha, o.reduzir)
            }
        }
        None => pdf_das_imagens(&escolhidos(), &destino, o),
        Some(f) if a().pdf => {
            let quais: Vec<usize> = if a().marcados.len() > 1 && !o.so_pagina { a().marcados.iter().copied().collect() } else { vec![pagina] };
            let fotos = paginas_como_imagem(&quais, 220.0);
            let varias = fotos.len() > 1;
            let base = destino[..destino.len() - ext.len() - 1].to_string();
            let mut ok = !fotos.is_empty();
            for (i, img) in fotos {
                let d = if varias { format!("{base} - {}.{ext}", i + 1) } else { destino.clone() };
                ok &= codificar(&img, f, o.qualidade, None).is_some_and(|b| gravar_atomico(&d, &b));
            }
            ok.then_some(()).ok_or_else(|| "codificar".into())
        }
        Some(f) => {
            let original = std::fs::read(&a().path).ok();
            achatar()
                .and_then(|img| codificar(&img, f, o.qualidade, original.as_deref()))
                .filter(|b| gravar_atomico(&destino, b))
                .map(|_| ())
                .ok_or_else(|| "codificar".into())
        }
    };
    match ok {
        // a imagem sem arquivo (colada) passa a ser o arquivo exportado
        Ok(()) if a().path.is_empty() => {
            a().path = destino;
            salvo();
            set_title();
        }
        Ok(()) => {}
        Err(x) => {
            eprintln!("exportar: {x}");
            avisar(if formato == Some(Formato::Heic) { "Este Windows não tem o codificador HEIC (Extensões HEIF na Microsoft Store)." } else { "Não foi possível exportar." });
        }
    }
    invalidate();
}

// ------------------------------------------------------------------ a imagem inteira

/// a imagem com a marcação desenhada em cima (tamanho real)
pub fn achatar() -> Option<Img> {
    let img = a().img.clone();
    if img.vazia() {
        return None;
    }
    com_marcas(&img, 0, 1.0)
}

/// a página `i` do PDF como está desenhada, com a marcação ainda não salva por cima
pub fn pagina_marcada(i: usize) -> Option<Img> {
    let p = a().pages.get(i).filter(|p| !p.px.is_empty())?;
    let (img, z) = (Img { w: p.pw, h: p.ph, px: p.px.clone() }, p.pw as f32 / p.w.max(1.0));
    com_marcas(&img, i as i32, z)
}

/// `img` com as marcas da página desenhadas, a `z` pixels por unidade da página
fn com_marcas(img: &Img, pagina: i32, z: f32) -> Option<Img> {
    if !a().anns.iter().any(|x| x.page == pagina) {
        return Some(img.clone());
    }
    let r = (|| -> Result<Img> {
        unsafe {
            let wb = a().wic.CreateBitmap(img.w, img.h, &GUID_WICPixelFormat32bppPBGRA, WICBitmapCacheOnLoad)?;
            let props = D2D1_RENDER_TARGET_PROPERTIES { pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED }, dpiX: 96.0, dpiY: 96.0, ..Default::default() };
            let rt = d2d().CreateWicBitmapRenderTarget(&wb, &props)?;
            let rt: ID2D1RenderTarget = rt.cast()?;
            let fundo = make_bitmap(&rt, img.w, img.h, &img.px).ok_or_else(|| Error::from(E_FAIL))?;
            let area = rf(0.0, 0.0, img.w as f32, img.h as f32);
            rt.BeginDraw();
            rt.Clear(Some(&col(0.0, 0.0, 0.0, 0.0)));
            rt.DrawBitmap(&fundo, Some(&area), 1.0, D2D1_BITMAP_INTERPOLATION_MODE_LINEAR, None);
            for an in a().anns.clone().iter().filter(|x| x.page == pagina && x.tool != T_REDACT) {
                marca::desenhar(&rt, an, area, z, true);
            }
            rt.EndDraw(None, None)?;
            let mut px = vec![0u8; img.px.len()];
            wb.CopyPixels(std::ptr::null(), img.w * 4, &mut px)?;
            Ok(Img { w: img.w, h: img.h, px })
        }
    })();
    match r {
        Ok(mut o) => {
            // as tarjas vão direto nos pixels: nada fica por baixo
            for an in a().anns.iter().filter(|x| x.page == pagina && x.tool == T_REDACT && x.pts.len() >= 2) {
                marca::tarja(&mut o, an.pts[0], an.pts[1], z);
            }
            Some(o)
        }
        Err(e) => {
            eprintln!("achatar: {e}");
            None
        }
    }
}

/// troca os pixels da imagem (um passo do desfazer)
pub fn trocar_imagem(nova: Img, limpar_marcas: bool) {
    lembrar();
    if limpar_marcas {
        a().anns.clear();
        a().sel = None;
    }
    a().selecao = None;
    a().mascara = None;
    a().img = Rc::new(nova);
    a().fit = true;
    mostrar_imagem();
    invalidate();
}

/// quartos de volta no sentido horário
pub fn girar(n: u8) {
    commit_edicoes();
    if a().pdf {
        let alvo = edicao::paginas_escolhidas();
        edicao::girar_paginas(&alvo, if n == 1 { 90 } else { -90 });
    } else if a().colecao && a().marcados.len() > 1 {
        lote(|img| Some(imagem::girar(&img, n)));
    } else if let Some(img) = achatar() {
        trocar_imagem(imagem::girar(&img, n), true);
    }
}

pub fn espelhar(horizontal: bool) {
    commit_edicoes();
    if a().pdf {
        return;
    }
    if let Some(img) = achatar() {
        trocar_imagem(imagem::espelhar(&img, horizontal), true);
    }
}

/// Ajustar Tamanho
pub fn redimensionar(w: u32, h: u32) {
    if a().colecao && a().marcados.len() > 1 {
        // várias: o mesmo lado maior para todas, cada uma na sua proporção
        let lado = w.max(h);
        lote(|img| {
            let k = lado as f32 / img.w.max(img.h) as f32;
            sistema::redimensionar(&img, ((img.w as f32 * k).round() as u32).max(1), ((img.h as f32 * k).round() as u32).max(1))
        });
        return;
    }
    if let Some(n) = achatar().and_then(|img| sistema::redimensionar(&img, w, h)) {
        trocar_imagem(n, true);
    }
}

/// aplica a mesma mudança às imagens selecionadas e grava cada uma (com a versão anterior guardada)
fn lote(f: impl Fn(Img) -> Option<Img>) {
    if !pode_largar() {
        return;
    }
    let arquivos = escolhidos();
    let pergunta = cf!(tr("Alterar e salvar %d imagens?"), arquivos.len() as i32);
    if message_box(&pergunta, &tr("Pré-Visualização"), MB_OKCANCEL | MB_ICONWARNING) != IDOK {
        return;
    }
    let mut falhas = 0;
    for p in &arquivos {
        let ok = (|| -> Option<()> {
            let fmt = Formato::da_extensao(&sistema::ext_of(p)).filter(|&f| f != Formato::Heic)?;
            let original = std::fs::read(p).ok()?;
            let n = f(sistema::decodificar(&original)?)?;
            let b = codificar(&n, fmt, 0.92, Some(&original))?;
            guardar_versao(p);
            gravar_atomico(p, &b).then_some(())
        })();
        falhas += ok.is_none() as i32;
    }
    if falhas > 0 {
        message_box(&cf!(tr("Não foi possível alterar %d imagens."), falhas), &tr("Pré-Visualização"), MB_OK | MB_ICONERROR);
    }
    let marcados = a().marcados.clone();
    lateral::esquecer_miniaturas();
    let p = a().path.clone();
    carregar(&p);
    a().marcados = marcados;
}

/// Remover Fundo
pub fn remover_fundo() {
    commit_edicoes();
    if a().pdf || a().img.vazia() {
        return;
    }
    let Some(img) = achatar() else { return };
    ocupado(true);
    let r = fundo::assunto(&img);
    ocupado(false);
    match r {
        Some((m, _)) => trocar_imagem(imagem::com_mascara(&img, &m), true),
        None => {
            message_box(&tr("Não foi encontrado um assunto para separar do fundo."), &tr("Pré-Visualização"), MB_OK | MB_ICONINFORMATION);
        }
    }
}

/// Copiar Assunto: só o primeiro plano, recortado, para a área de transferência
pub fn copiar_assunto() {
    commit_edicoes();
    if a().pdf || a().img.vazia() {
        return;
    }
    let Some(img) = achatar() else { return };
    ocupado(true);
    let r = fundo::assunto(&img);
    ocupado(false);
    let recorte = r.and_then(|(m, _)| {
        let c = imagem::caixa_da_mascara(&m, img.w)?;
        imagem::recortar(&imagem::com_mascara(&img, &m), c.0, c.1, c.2, c.3)
    });
    match recorte {
        Some(r) => {
            if sistema::copiar_imagem(&r) {
                aviso_copiado();
            }
        }
        None => {
            message_box(&tr("Não foi encontrado um assunto para separar do fundo."), &tr("Pré-Visualização"), MB_OK | MB_ICONINFORMATION);
        }
    }
}
