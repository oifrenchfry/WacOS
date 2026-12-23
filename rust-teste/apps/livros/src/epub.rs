//! O EPUB: um zip com o índice (META-INF/container.xml -> o pacote .opf), os capítulos em XHTML na ordem de leitura
//! (spine), o sumário (nav do EPUB 3 ou NCX do 2) e a capa. O livro é extraído para uma pasta e lido de lá.
//! Sem Windows aqui.

use std::io::{Read, Seek};
use std::path::Path;

/// um zip maior que isto, extraído, é recusado
const MAX_TOTAL: u64 = 1 << 30;
const MAX_ARQUIVOS: usize = 20_000;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Entrada {
    pub titulo: String,
    /// caminho dentro do livro, com "#âncora" se houver
    pub destino: String,
    /// 0 = capítulo, 1 = subcapítulo...
    pub nivel: u8,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Livro {
    pub titulo: String,
    pub autor: String,
    /// caminho da imagem da capa dentro do livro
    pub capa: Option<String>,
    /// os capítulos, na ordem de leitura
    pub ordem: Vec<String>,
    pub sumario: Vec<Entrada>,
}

#[derive(Debug, PartialEq)]
pub enum Erro {
    /// não é um EPUB (ou está quebrado)
    Invalido,
    /// protegido por DRM: não dá para ler
    Protegido,
}

/// "%20" -> " " (o OPF e o sumário escrevem endereços; o zip guarda nomes)
pub fn decodificar(s: &str) -> String {
    let b = s.as_bytes();
    let mut o = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' && i + 2 < b.len() {
            if let (Some(a), Some(c)) = ((b[i + 1] as char).to_digit(16), (b[i + 2] as char).to_digit(16)) {
                o.push((a * 16 + c) as u8);
                i += 3;
                continue;
            }
        }
        o.push(b[i]);
        i += 1;
    }
    String::from_utf8_lossy(&o).into_owned()
}

/// um caminho dentro do livro como parte de um endereço
pub fn codificar(caminho: &str) -> String {
    let mut o = String::new();
    for b in caminho.bytes() {
        if b.is_ascii_alphanumeric() || b"-._~/!$'()*+,;=@".contains(&b) {
            o.push(b as char);
        } else {
            o.push_str(&format!("%{b:02X}"));
        }
    }
    o
}

/// junta um href (relativo ao arquivo em `base`) com a pasta de `base`; None se sair do livro
pub fn juntar(base: &str, href: &str) -> Option<String> {
    let (href, ancora) = match href.split_once('#') {
        Some((h, a)) => (h, Some(a)),
        None => (href, None),
    };
    if href.contains("://") || href.starts_with("data:") || href.starts_with("mailto:") {
        return None;
    }
    let mut partes: Vec<String> = base.split('/').map(str::to_string).collect();
    if !href.is_empty() {
        partes.pop();
        if href.starts_with('/') {
            partes.clear();
        }
        for p in decodificar(href).split('/') {
            match p {
                "" | "." => {}
                ".." => {
                    partes.pop()?;
                }
                p if p.contains(['\\', ':']) => return None,
                p => partes.push(p.to_string()),
            }
        }
    }
    let mut r = partes.join("/");
    if r.is_empty() {
        return None;
    }
    if let Some(a) = ancora.filter(|a| !a.is_empty()) {
        r.push('#');
        r.push_str(a);
    }
    Some(r)
}

/// caminho de um arquivo do livro que pode ser lido ou gravado: relativo, sem "..", sem unidade
pub fn caminho_ok(p: &str) -> bool {
    !p.is_empty() && !p.starts_with('/') && !p.contains(['\\', ':', '\0']) && p.split('/').all(|s| s != ".." && !s.ends_with('.') && !s.ends_with(' '))
}

fn xml<'a>(t: &'a str) -> Option<roxmltree::Document<'a>> {
    // o sumário (.ncx) costuma ter um DOCTYPE
    let o = roxmltree::ParsingOptions { allow_dtd: true, ..Default::default() };
    roxmltree::Document::parse_with_options(t.trim_start_matches('\u{feff}').trim_start(), o).ok()
}

/// o texto de um nó, com os espaços juntos
fn texto(n: roxmltree::Node) -> String {
    n.descendants().filter(|d| d.is_text()).filter_map(|d| d.text()).collect::<Vec<_>>().join(" ").split_whitespace().collect::<Vec<_>>().join(" ")
}

/// onde está o .opf
fn pacote(container: &str) -> Option<String> {
    let d = xml(container)?;
    let p = d.descendants().find(|n| n.tag_name().name() == "rootfile")?.attribute("full-path")?.to_string();
    caminho_ok(&p).then_some(p)
}

/// DRM: o encryption.xml cifra capítulos (fontes embaralhadas, sozinhas, são permitidas)
pub fn protegido(encryption: &str) -> bool {
    let Some(d) = xml(encryption) else { return true };
    d.descendants().filter(|n| n.tag_name().name() == "CipherReference").filter_map(|n| n.attribute("URI")).any(|u| {
        let u = u.to_ascii_lowercase();
        [".xhtml", ".html", ".htm", ".xml", ".css", ".jpg", ".jpeg", ".png"].iter().any(|e| u.ends_with(e))
    })
}

struct Peca {
    id: String,
    caminho: String,
    tipo: String,
    propriedades: String,
}

/// lê o pacote (.opf); `ler` devolve o texto de um arquivo do livro
pub fn ler_pacote(opf_caminho: &str, opf: &str, ler: &mut dyn FnMut(&str) -> Option<String>) -> Option<Livro> {
    let d = xml(opf)?;
    let acha = |nome: &str| d.descendants().find(|n| n.is_element() && n.tag_name().name() == nome);
    let titulo = acha("title").map(texto).unwrap_or_default();
    let autor = d.descendants().filter(|n| n.tag_name().name() == "creator").map(texto).filter(|s| !s.is_empty()).collect::<Vec<_>>().join(", ");
    let pecas: Vec<Peca> = acha("manifest")?
        .children()
        .filter(|n| n.tag_name().name() == "item")
        .filter_map(|n| {
            Some(Peca {
                id: n.attribute("id")?.to_string(),
                caminho: juntar(opf_caminho, n.attribute("href")?)?,
                tipo: n.attribute("media-type").unwrap_or_default().to_string(),
                propriedades: n.attribute("properties").unwrap_or_default().to_string(),
            })
        })
        .collect();
    let por_id = |id: &str| pecas.iter().find(|p| p.id == id);
    let spine = acha("spine")?;
    let ordem: Vec<String> = spine
        .children()
        .filter(|n| n.tag_name().name() == "itemref" && n.attribute("linear") != Some("no"))
        .filter_map(|n| por_id(n.attribute("idref")?).map(|p| p.caminho.clone()))
        .filter(|p| caminho_ok(p))
        .collect();
    if ordem.is_empty() {
        return None;
    }
    let imagem = |p: &&Peca| p.tipo.starts_with("image/");
    let capa = pecas
        .iter()
        .find(|p| p.propriedades.split_whitespace().any(|x| x == "cover-image"))
        .or_else(|| {
            let id = d.descendants().find(|n| n.tag_name().name() == "meta" && n.attribute("name") == Some("cover"))?.attribute("content")?;
            por_id(id).filter(imagem)
        })
        .or_else(|| pecas.iter().filter(imagem).find(|p| p.id.to_ascii_lowercase().contains("cover") || p.caminho.to_ascii_lowercase().contains("cover")))
        .map(|p| p.caminho.clone())
        .filter(|p| caminho_ok(p));
    let mut sumario = Vec::new();
    if let Some(nav) = pecas.iter().find(|p| p.propriedades.split_whitespace().any(|x| x == "nav")) {
        if let Some(t) = ler(&nav.caminho) {
            sumario = sumario_nav(&nav.caminho, &t);
        }
    }
    if sumario.is_empty() {
        let ncx = spine.attribute("toc").and_then(por_id).or_else(|| pecas.iter().find(|p| p.tipo == "application/x-dtbncx+xml"));
        if let Some(ncx) = ncx {
            if let Some(t) = ler(&ncx.caminho) {
                sumario = sumario_ncx(&ncx.caminho, &t);
            }
        }
    }
    Some(Livro { titulo, autor, capa, ordem, sumario })
}

/// EPUB 3: <nav epub:type="toc"><ol><li><a href>…</a><ol>…
fn sumario_nav(base: &str, t: &str) -> Vec<Entrada> {
    let Some(d) = xml(t) else { return Vec::new() };
    let navs: Vec<_> = d.descendants().filter(|n| n.tag_name().name() == "nav").collect();
    let toc = navs.iter().find(|n| n.attributes().any(|a| a.name() == "type" && a.value() == "toc")).or_else(|| navs.first());
    let Some(toc) = toc else { return Vec::new() };
    toc.descendants()
        .filter(|n| n.tag_name().name() == "a")
        .filter_map(|a| {
            let nivel = a.ancestors().take_while(|x| x != toc).filter(|x| x.tag_name().name() == "ol").count().saturating_sub(1).min(4) as u8;
            let e = Entrada { titulo: texto(a), destino: juntar(base, a.attribute("href")?)?, nivel };
            (!e.titulo.is_empty()).then_some(e)
        })
        .collect()
}

/// EPUB 2: <navMap><navPoint><navLabel><text/></navLabel><content src/>
fn sumario_ncx(base: &str, t: &str) -> Vec<Entrada> {
    let Some(d) = xml(t) else { return Vec::new() };
    d.descendants()
        .filter(|n| n.tag_name().name() == "navPoint")
        .filter_map(|p| {
            let filho = |nome: &str| p.children().find(|c| c.tag_name().name() == nome);
            let nivel = p.ancestors().skip(1).filter(|x| x.tag_name().name() == "navPoint").count().min(4) as u8;
            let e = Entrada { titulo: filho("navLabel").map(texto)?, destino: juntar(base, filho("content")?.attribute("src")?)?, nivel };
            (!e.titulo.is_empty()).then_some(e)
        })
        .collect()
}

fn ler_do_zip<R: Read + Seek>(zip: &mut zip::ZipArchive<R>, nome: &str) -> Option<String> {
    let f = zip.by_name(nome).ok()?;
    let mut b = Vec::new();
    f.take(8 << 20).read_to_end(&mut b).ok()?;
    Some(match b.as_slice() {
        [0xFF, 0xFE, r @ ..] => String::from_utf16_lossy(&r.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect::<Vec<_>>()),
        [0xFE, 0xFF, r @ ..] => String::from_utf16_lossy(&r.chunks_exact(2).map(|c| u16::from_be_bytes([c[0], c[1]])).collect::<Vec<_>>()),
        _ => String::from_utf8_lossy(&b).into_owned(),
    })
}

/// lê o índice de um EPUB aberto
pub fn ler<R: Read + Seek>(zip: &mut zip::ZipArchive<R>) -> Result<Livro, Erro> {
    let container = ler_do_zip(zip, "META-INF/container.xml").ok_or(Erro::Invalido)?;
    if ler_do_zip(zip, "META-INF/encryption.xml").is_some_and(|e| protegido(&e)) {
        return Err(Erro::Protegido);
    }
    let opf = pacote(&container).ok_or(Erro::Invalido)?;
    let t = ler_do_zip(zip, &opf).ok_or(Erro::Invalido)?;
    ler_pacote(&opf, &t, &mut |n| ler_do_zip(zip, n.split('#').next().unwrap_or(n))).ok_or(Erro::Invalido)
}

/// extrai tudo para `destino`; arquivos com caminho fora da pasta ficam de fora
pub fn extrair<R: Read + Seek>(zip: &mut zip::ZipArchive<R>, destino: &Path) -> std::io::Result<()> {
    let grande = || std::io::Error::other("livro grande demais");
    if zip.len() > MAX_ARQUIVOS {
        return Err(grande());
    }
    let mut total = 0u64;
    for i in 0..zip.len() {
        let mut f = zip.by_index(i).map_err(std::io::Error::other)?;
        let Ok(nome) = f.name().map(|n| n.into_owned()) else { continue };
        if f.is_dir() || !caminho_ok(&nome) || f.enclosed_name().is_none() {
            continue;
        }
        let p = destino.join(&nome);
        if let Some(pai) = p.parent() {
            std::fs::create_dir_all(pai)?;
        }
        let mut saida = std::fs::File::create(&p)?;
        // o tamanho do cabeçalho pode mentir: conta o que sai de fato
        total += std::io::copy(&mut (&mut f).take(MAX_TOTAL - total + 1), &mut saida)?;
        if total > MAX_TOTAL {
            return Err(grande());
        }
    }
    Ok(())
}

/// identificador de um arquivo: o tamanho e o FNV do conteúdo (adicionar de novo não duplica)
pub fn identidade(mut r: impl Read) -> std::io::Result<String> {
    let mut h = 0xcbf29ce484222325u64;
    let mut n = 0u64;
    let mut b = vec![0u8; 1 << 16];
    loop {
        let k = r.read(&mut b)?;
        if k == 0 {
            break;
        }
        n += k as u64;
        for &x in &b[..k] {
            h = (h ^ x as u64).wrapping_mul(0x100000001b3);
        }
    }
    Ok(format!("{h:016x}{n:x}"))
}
