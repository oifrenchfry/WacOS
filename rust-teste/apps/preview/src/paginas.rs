//! Mexer no PDF, como na Pré-Visualização do Mac: girar, apagar, reordenar e juntar páginas, e preencher
//! formulários (campos de texto, caixas, botões de opção e listas). Só o lopdf, sem nada do Windows.

use lopdf::{dictionary, Dictionary, Document, Object, ObjectId, Stream, StringFormat};

pub type Erro = String;

fn e<T: std::fmt::Display>(x: T) -> Erro {
    x.to_string()
}

/// PDFs com senha só são mostrados: regravar exigiria cifrar de novo
pub fn abrir(caminho: &std::path::Path) -> Result<Document, Erro> {
    let d = Document::load(caminho).map_err(e)?;
    if d.is_encrypted() {
        return Err("cifrado".into());
    }
    Ok(d)
}

pub enum Cifra {
    /// o PDF decifrado, pronto para mostrar
    Aberto(Vec<u8>),
    /// tem senha, e a que veio não serve (ou não veio)
    Senha,
    /// não é um PDF cifrado que o lopdf saiba ler
    Nao,
}

pub fn decifrar(caminho: &std::path::Path, senha: &str) -> Cifra {
    if !Document::load(caminho).is_ok_and(|d| d.is_encrypted()) {
        return Cifra::Nao;
    }
    match Document::load_with_password(caminho, senha) {
        Ok(mut d) => {
            let mut b = Vec::new();
            if d.save_to(&mut b).is_ok() {
                Cifra::Aberto(b)
            } else {
                Cifra::Nao
            }
        }
        Err(lopdf::Error::InvalidPassword) => Cifra::Senha,
        Err(_) => Cifra::Nao,
    }
}

pub(crate) fn paginas(d: &Document) -> Vec<ObjectId> {
    d.get_pages().into_values().collect()
}

pub(crate) fn resolver<'a>(d: &'a Document, o: &'a Object) -> &'a Object {
    d.dereference(o).map(|x| x.1).unwrap_or(o)
}

/// o valor de `chave` no dicionário ou num dos pais (páginas e campos herdam)
pub(crate) fn herdado<'a>(d: &'a Document, id: ObjectId, chave: &[u8]) -> Option<&'a Object> {
    let mut atual = d.get_object(id).ok()?.as_dict().ok()?;
    for _ in 0..32 {
        if let Ok(v) = atual.get(chave) {
            return Some(v);
        }
        atual = d.get_object(atual.get(b"Parent").ok()?.as_reference().ok()?).ok()?.as_dict().ok()?;
    }
    None
}

/// copia para cada página o que ela herdava da árvore, para poder mudar de lugar
pub(crate) fn achatar(d: &mut Document) {
    for id in paginas(d) {
        let mut copiar = Vec::new();
        for chave in [&b"Resources"[..], b"MediaBox", b"CropBox", b"Rotate"] {
            if let Some(v) = herdado(d, id, chave) {
                copiar.push((chave.to_vec(), v.clone()));
            }
        }
        if let Ok(p) = d.get_dictionary_mut(id) {
            for (k, v) in copiar {
                p.set(k, v);
            }
        }
    }
}

/// refaz a árvore de páginas com `ordem` (todas filhas da raiz)
pub(crate) fn montar(d: &mut Document, ordem: Vec<ObjectId>) -> Result<(), Erro> {
    let raiz = d.catalog().map_err(e)?.get(b"Pages").and_then(Object::as_reference).map_err(e)?;
    for &id in &ordem {
        d.get_dictionary_mut(id).map_err(e)?.set("Parent", raiz);
    }
    let n = ordem.len() as i64;
    let r = d.get_dictionary_mut(raiz).map_err(e)?;
    r.set("Kids", ordem.into_iter().map(Object::Reference).collect::<Vec<_>>());
    r.set("Count", n);
    for k in [&b"Resources"[..], b"MediaBox", b"CropBox", b"Rotate"] {
        r.remove(k);
    }
    d.prune_objects();
    Ok(())
}

/// gira a página `i` em passos de 90 graus (positivo = horário)
pub fn girar(d: &mut Document, i: usize, graus: i64) -> Result<(), Erro> {
    let id = *paginas(d).get(i).ok_or("página")?;
    let r = herdado(d, id, b"Rotate").and_then(|o| resolver(d, o).as_i64().ok()).unwrap_or(0);
    d.get_dictionary_mut(id).map_err(e)?.set("Rotate", (r + graus).rem_euclid(360));
    Ok(())
}

/// recorta a página `i`; `area` em frações da página como é vista. O resto continua no arquivo, só não aparece.
pub fn recortar(d: &mut Document, i: usize, area: [f32; 4]) -> Result<(), Erro> {
    let id = *paginas(d).get(i).ok_or("página")?;
    let caixa = herdado(d, id, b"CropBox").and_then(|o| numeros(d, o)).or_else(|| herdado(d, id, b"MediaBox").and_then(|o| numeros(d, o))).unwrap_or([0.0, 0.0, 612.0, 792.0]);
    let giro = herdado(d, id, b"Rotate").and_then(|o| resolver(d, o).as_i64().ok()).unwrap_or(0);
    let r = da_vista(area, caixa, giro);
    d.get_dictionary_mut(id).map_err(e)?.set("CropBox", r.iter().map(|&v| Object::Real(v as _)).collect::<Vec<_>>());
    Ok(())
}

/// o contrário de `na_vista`: de frações da página como é vista para coordenadas do PDF
pub fn da_vista(area: [f32; 4], caixa: [f32; 4], giro: i64) -> [f32; 4] {
    let (w, h) = (caixa[2] - caixa[0], caixa[3] - caixa[1]);
    let p = |x: f32, y: f32| {
        let (u, v) = match giro.rem_euclid(360) {
            90 => (y, x),
            180 => (1.0 - x, y),
            270 => (1.0 - y, 1.0 - x),
            _ => (x, 1.0 - y),
        };
        (caixa[0] + u * w, caixa[1] + v * h)
    };
    let (a, b) = (p(area[0].clamp(0.0, 1.0), area[1].clamp(0.0, 1.0)), p(area[2].clamp(0.0, 1.0), area[3].clamp(0.0, 1.0)));
    [a.0.min(b.0), a.1.min(b.1), a.0.max(b.0), a.1.max(b.1)]
}

/// a última página não sai: um PDF sem páginas não abre
pub fn apagar(d: &mut Document, i: usize) -> Result<(), Erro> {
    achatar(d);
    let mut v = paginas(d);
    if i >= v.len() || v.len() < 2 {
        return Err("página".into());
    }
    let fora = v.remove(i);
    super::pdfx::esquecer_paginas(d, &[fora]);
    montar(d, v)
}

/// a página `de` passa a ser a `para`
pub fn mover(d: &mut Document, de: usize, para: usize) -> Result<(), Erro> {
    achatar(d);
    let mut v = paginas(d);
    if de >= v.len() || para >= v.len() {
        return Err("página".into());
    }
    let p = v.remove(de);
    v.insert(para, p);
    montar(d, v)
}

/// as páginas na ordem pedida (`ordem[k]` = a página que passa a ser a k-ésima)
pub fn reordenar(d: &mut Document, ordem: &[usize]) -> Result<(), Erro> {
    achatar(d);
    let v = paginas(d);
    let mut vistos = vec![false; v.len()];
    for &i in ordem {
        if i >= v.len() || std::mem::replace(&mut vistos[i], true) {
            return Err("página".into());
        }
    }
    if ordem.len() != v.len() {
        return Err("página".into());
    }
    montar(d, ordem.iter().map(|&i| v[i]).collect())
}

/// põe todas as páginas de `outro` antes da posição `em` e diz quantas entraram
pub fn inserir(d: &mut Document, em: usize, mut outro: Document) -> Result<usize, Erro> {
    achatar(d);
    outro.renumber_objects_with(d.max_id + 1);
    achatar(&mut outro);
    let novas = paginas(&outro);
    let mut v = paginas(d);
    d.max_id = outro.max_id;
    d.objects.extend(outro.objects);
    let em = em.min(v.len());
    let n = novas.len();
    v.splice(em..em, novas);
    montar(d, v)?;
    Ok(n)
}

// ------------------------------------------------------------------ formulários

#[derive(Clone, Debug, PartialEq)]
pub enum Tipo {
    Texto { multilinha: bool },
    /// caixa de seleção ou botão de opção, com o nome do estado "ligado"
    Marca { ligado: bool, estado: Vec<u8> },
    Lista(Vec<String>),
}

#[derive(Clone, Debug)]
pub struct Campo {
    pub pagina: usize,
    /// o retângulo na página como é vista, em frações (esquerda, cima, direita, baixo)
    pub area: [f32; 4],
    pub id: ObjectId,
    pub tipo: Tipo,
    pub valor: String,
}

/// texto de um PDF: UTF-16BE com BOM, ou (quase) Latin-1
pub(crate) fn texto(o: &Object) -> String {
    match o {
        Object::String(b, _) if b.starts_with(&[0xFE, 0xFF]) => String::from_utf16_lossy(&b[2..].chunks_exact(2).map(|c| u16::from_be_bytes([c[0], c[1]])).collect::<Vec<_>>()),
        Object::String(b, _) => b.iter().map(|&c| c as char).collect(),
        Object::Name(n) => String::from_utf8_lossy(n).into_owned(),
        _ => String::new(),
    }
}

pub(crate) fn para_pdf(s: &str) -> Object {
    if s.is_ascii() {
        return Object::string_literal(s);
    }
    let mut b = vec![0xFE, 0xFF];
    b.extend(s.encode_utf16().flat_map(|c| c.to_be_bytes()));
    Object::String(b, StringFormat::Hexadecimal)
}

pub(crate) fn numeros(d: &Document, o: &Object) -> Option<[f32; 4]> {
    let a = resolver(d, o).as_array().ok()?;
    let v: Vec<f32> = a.iter().filter_map(|x| resolver(d, x).as_float().ok().map(|f| f as f32)).collect();
    let v: [f32; 4] = v.try_into().ok()?;
    Some([v[0].min(v[2]), v[1].min(v[3]), v[0].max(v[2]), v[1].max(v[3])])
}

/// de coordenadas do PDF (origem embaixo) para frações da página como é vista
pub fn na_vista(r: [f32; 4], caixa: [f32; 4], giro: i64) -> [f32; 4] {
    let (w, h) = ((caixa[2] - caixa[0]).max(1.0), (caixa[3] - caixa[1]).max(1.0));
    let p = |x: f32, y: f32| {
        let (u, v) = ((x - caixa[0]) / w, (y - caixa[1]) / h);
        match giro.rem_euclid(360) {
            90 => (v, u),
            180 => (1.0 - u, v),
            270 => (1.0 - v, 1.0 - u),
            _ => (u, 1.0 - v),
        }
    };
    let (a, b) = (p(r[0], r[1]), p(r[2], r[3]));
    [a.0.min(b.0), a.1.min(b.1), a.0.max(b.0), a.1.max(b.1)]
}

/// o nome do estado ligado de um botão: a chave de /AP /N que não é Off
fn estado_ligado(d: &Document, w: &Dictionary) -> Vec<u8> {
    w.get(b"AP")
        .ok()
        .and_then(|a| resolver(d, a).as_dict().ok())
        .and_then(|a| a.get(b"N").ok())
        .and_then(|n| resolver(d, n).as_dict().ok())
        .and_then(|n| n.iter().map(|x| x.0.clone()).find(|k| k != b"Off"))
        .unwrap_or_else(|| b"Yes".to_vec())
}

/// os campos que dá para preencher, na ordem das páginas
pub fn campos(d: &Document) -> Vec<Campo> {
    let mut v = Vec::new();
    for (pagina, pid) in paginas(d).into_iter().enumerate() {
        let caixa = herdado(d, pid, b"CropBox").and_then(|o| numeros(d, o)).or_else(|| herdado(d, pid, b"MediaBox").and_then(|o| numeros(d, o))).unwrap_or([0.0, 0.0, 612.0, 792.0]);
        let giro = herdado(d, pid, b"Rotate").and_then(|o| resolver(d, o).as_i64().ok()).unwrap_or(0);
        let Some(anots) = d.get_object(pid).ok().and_then(|o| o.as_dict().ok()).and_then(|p| p.get(b"Annots").ok()).and_then(|a| resolver(d, a).as_array().ok()) else { continue };
        for a in anots {
            let Ok(id) = a.as_reference() else { continue };
            let Some(w) = d.get_object(id).ok().and_then(|o| o.as_dict().ok()) else { continue };
            if w.get(b"Subtype").and_then(Object::as_name).ok() != Some(b"Widget") {
                continue;
            }
            let Some(area) = w.get(b"Rect").ok().and_then(|r| numeros(d, r)) else { continue };
            let ff = herdado(d, id, b"Ff").and_then(|o| resolver(d, o).as_i64().ok()).unwrap_or(0);
            if ff & 1 != 0 {
                continue; // só leitura
            }
            let valor = herdado(d, id, b"V").map(|o| texto(resolver(d, o))).unwrap_or_default();
            let tipo = match herdado(d, id, b"FT").and_then(|o| o.as_name().ok()) {
                Some(b"Tx") => Tipo::Texto { multilinha: ff & (1 << 12) != 0 },
                Some(b"Btn") if ff & (1 << 16) == 0 => {
                    let estado = estado_ligado(d, w);
                    let atual = w.get(b"AS").and_then(Object::as_name).ok();
                    Tipo::Marca { ligado: atual == Some(&estado[..]), estado }
                }
                Some(b"Ch") => {
                    let opcoes = herdado(d, id, b"Opt")
                        .and_then(|o| resolver(d, o).as_array().ok())
                        .map(|a| {
                            a.iter()
                                .map(|x| match resolver(d, x) {
                                    Object::Array(par) => par.get(1).map(|y| texto(resolver(d, y))).unwrap_or_default(),
                                    x => texto(x),
                                })
                                .collect()
                        })
                        .unwrap_or_default();
                    Tipo::Lista(opcoes)
                }
                _ => continue,
            };
            v.push(Campo { pagina, area: na_vista(area, caixa, giro), id, tipo, valor });
        }
    }
    v
}

/// o campo dono do widget: o próprio, ou o pai quando o widget não tem nome (/T)
fn dono(d: &Document, widget: ObjectId) -> ObjectId {
    let Some(w) = d.get_object(widget).ok().and_then(|o| o.as_dict().ok()) else { return widget };
    match w.get(b"Parent").and_then(Object::as_reference) {
        Ok(p) if !w.has(b"T") => p,
        _ => widget,
    }
}

/// os visualizadores refazem a aparência a partir do valor
fn pedir_aparencias(d: &mut Document) {
    let Ok(cat) = d.trailer.get(b"Root").and_then(Object::as_reference) else { return };
    let form = d.get_dictionary_mut(cat).ok().and_then(|c| c.get(b"AcroForm").ok().cloned());
    match form {
        Some(Object::Reference(id)) => {
            if let Ok(f) = d.get_dictionary_mut(id) {
                f.set("NeedAppearances", true);
            }
        }
        Some(Object::Dictionary(mut f)) => {
            f.set("NeedAppearances", true);
            if let Ok(c) = d.get_dictionary_mut(cat) {
                c.set("AcroForm", f);
            }
        }
        _ => {}
    }
}

/// as linhas de `s` numa caixa de `largura` pontos (a Helvetica tem em média meio corpo por letra)
fn quebrar(s: &str, corpo: f32, largura: f32) -> Vec<String> {
    let cabem = ((largura / (corpo * 0.5)) as usize).max(1);
    let mut v = Vec::new();
    for par in s.split('\n') {
        let mut linha = String::new();
        for palavra in par.split(' ') {
            if !linha.is_empty() && linha.chars().count() + 1 + palavra.chars().count() > cabem {
                v.push(std::mem::take(&mut linha));
            }
            if !linha.is_empty() {
                linha.push(' ');
            }
            linha.push_str(palavra);
        }
        v.push(linha);
    }
    v
}

/// o desenho do texto dentro do campo (o que o Windows mostra)
fn aparencia(d: &mut Document, widget: ObjectId, s: &str, multilinha: bool) -> Result<(), Erro> {
    let w = d.get_object(widget).map_err(e)?.as_dict().map_err(e)?;
    let r = w.get(b"Rect").ok().and_then(|r| numeros(d, r)).ok_or("campo")?;
    let (lg, al) = (r[2] - r[0], r[3] - r[1]);
    // o corpo pedido em /DA ("/Helv 12 Tf"); 0 = automático
    let da = herdado(d, widget, b"DA").map(|o| texto(resolver(d, o))).unwrap_or_default();
    let partes: Vec<&str> = da.split_whitespace().collect();
    let pedido = partes.iter().position(|&p| p == "Tf").filter(|&i| i >= 1).and_then(|i| partes[i - 1].parse::<f32>().ok()).unwrap_or(0.0);
    let corpo = if pedido > 0.0 { pedido } else if multilinha { 11.0 } else { (al * 0.68).clamp(5.0, 14.0) };
    let linhas = if multilinha { quebrar(s, corpo, lg - 4.0) } else { vec![s.replace(['\r', '\n'], " ")] };
    let mut y = if multilinha { al - 2.0 - corpo * 0.85 } else { (al - corpo) / 2.0 + corpo * 0.22 };
    let mut fluxo = format!("/Tx BMC q 1 1 {:.2} {:.2} re W n BT /Helv {corpo:.2} Tf 0 g\n", lg - 2.0, al - 2.0).into_bytes();
    for l in linhas {
        fluxo.extend(format!("1 0 0 1 2 {y:.2} Tm (").into_bytes());
        for c in l.chars() {
            // a Helvetica padrão (WinAnsi) não tem tudo: o que falta vira ?
            let b = if (c as u32) < 256 { c as u32 as u8 } else { b'?' };
            if matches!(b, b'(' | b')' | b'\\') {
                fluxo.push(b'\\');
            }
            fluxo.push(b);
        }
        fluxo.extend(b") Tj\n");
        y -= corpo * 1.15;
    }
    fluxo.extend(b"ET Q EMC");
    let fonte = d.add_object(dictionary! { "Type" => "Font", "Subtype" => "Type1", "BaseFont" => "Helvetica", "Encoding" => "WinAnsiEncoding" });
    let forma = d.add_object(Stream::new(
        dictionary! {
            "Type" => "XObject", "Subtype" => "Form",
            "BBox" => vec![0.into(), 0.into(), Object::Real(lg as _), Object::Real(al as _)],
            "Resources" => dictionary! { "Font" => dictionary! { "Helv" => fonte } },
        },
        fluxo,
    ));
    d.get_dictionary_mut(widget).map_err(e)?.set("AP", dictionary! { "N" => forma });
    Ok(())
}

/// escreve `valor` num campo de texto ou lista
pub fn preencher(d: &mut Document, campo: &Campo, valor: &str) -> Result<(), Erro> {
    let multilinha = matches!(campo.tipo, Tipo::Texto { multilinha: true });
    let pai = dono(d, campo.id);
    let c = d.get_dictionary_mut(pai).map_err(e)?;
    c.set("V", para_pdf(valor));
    c.remove(b"I");
    // o mesmo campo pode aparecer em vários lugares
    let irmaos: Vec<ObjectId> = if pai == campo.id { vec![campo.id] } else { c.get(b"Kids").and_then(Object::as_array).map(|k| k.iter().filter_map(|x| x.as_reference().ok()).collect()).unwrap_or_else(|_| vec![campo.id]) };
    for w in irmaos {
        aparencia(d, w, valor, multilinha)?;
    }
    pedir_aparencias(d);
    Ok(())
}

/// liga ou desliga uma caixa; num grupo de opções, ligar uma desliga as outras
pub fn marcar(d: &mut Document, campo: &Campo) -> Result<(), Erro> {
    let Tipo::Marca { ligado, estado } = &campo.tipo else { return Err("campo".into()) };
    let novo = if *ligado { b"Off".to_vec() } else { estado.clone() };
    let pai = dono(d, campo.id);
    let c = d.get_dictionary_mut(pai).map_err(e)?;
    c.set("V", Object::Name(novo.clone()));
    let grupo: Vec<ObjectId> = if pai == campo.id { vec![campo.id] } else { c.get(b"Kids").and_then(Object::as_array).map(|k| k.iter().filter_map(|x| x.as_reference().ok()).collect()).unwrap_or_else(|_| vec![campo.id]) };
    for w in grupo {
        let Ok(dic) = d.get_object(w).and_then(Object::as_dict) else { continue };
        let dele = estado_ligado(d, dic);
        let como = if novo != b"Off" && dele == novo { dele } else { b"Off".to_vec() };
        d.get_dictionary_mut(w).map_err(e)?.set("AS", Object::Name(como));
    }
    Ok(())
}

#[cfg(test)]
mod testes {
    use super::*;

    /// um PDF com `n` páginas de larguras 100, 101, 102..., com a MediaBox herdada na primeira
    fn pdf(n: usize, base: i64) -> Document {
        let mut d = Document::with_version("1.5");
        let raiz = d.new_object_id();
        let kids: Vec<Object> = (0..n)
            .map(|i| {
                let mut p = dictionary! { "Type" => "Page", "Parent" => raiz };
                if i > 0 {
                    p.set("MediaBox", vec![0.into(), 0.into(), (base + i as i64).into(), 200.into()]);
                }
                d.add_object(p).into()
            })
            .collect();
        d.objects.insert(raiz, Object::Dictionary(dictionary! { "Type" => "Pages", "Kids" => kids, "Count" => n as i64, "MediaBox" => vec![0.into(), 0.into(), base.into(), 200.into()] }));
        let cat = d.add_object(dictionary! { "Type" => "Catalog", "Pages" => raiz });
        d.trailer.set("Root", cat);
        d
    }

    fn reler(d: &mut Document) -> Document {
        let mut b = Vec::new();
        d.save_to(&mut b).unwrap();
        Document::load_mem(&b).unwrap()
    }

    fn larguras(d: &Document) -> Vec<i64> {
        paginas(d).iter().map(|&id| herdado(d, id, b"MediaBox").unwrap().as_array().unwrap()[2].as_i64().unwrap()).collect()
    }

    #[test]
    fn recorte_volta_para_o_mesmo_lugar_em_qualquer_giro() {
        let caixa = [10.0, 20.0, 410.0, 620.0];
        let area = [0.1, 0.2, 0.6, 0.9];
        for giro in [0, 90, 180, 270, -90] {
            let volta = na_vista(da_vista(area, caixa, giro), caixa, giro);
            for (a, b) in area.iter().zip(volta) {
                assert!((a - b).abs() < 1e-4, "giro {giro}: {volta:?}");
            }
        }
    }

    #[test]
    fn mover_apagar_girar_inserir() {
        let mut d = pdf(3, 100);
        mover(&mut d, 0, 2).unwrap();
        assert_eq!(larguras(&reler(&mut d)), [101, 102, 100]);
        apagar(&mut d, 1).unwrap();
        assert_eq!(larguras(&reler(&mut d)), [101, 100]);
        assert_eq!(inserir(&mut d, 1, pdf(2, 500)).unwrap(), 2);
        assert_eq!(larguras(&reler(&mut d)), [101, 500, 501, 100]);
        girar(&mut d, 0, -90).unwrap();
        let l = reler(&mut d);
        assert_eq!(herdado(&l, paginas(&l)[0], b"Rotate").unwrap().as_i64().unwrap(), 270);
        assert!(apagar(&mut pdf(1, 10), 0).is_err());
    }

    #[test]
    fn retangulos_girados() {
        let caixa = [0.0, 0.0, 100.0, 200.0];
        // um campo no canto de cima à esquerda
        let r = [0.0, 180.0, 10.0, 200.0];
        // girada 90 graus no horário, ele vai para cima à direita
        for (giro, esperado) in [(0, [0.0, 0.0, 0.1, 0.1]), (90, [0.9, 0.0, 1.0, 0.1]), (180, [0.9, 0.9, 1.0, 1.0]), (270, [0.0, 0.9, 0.1, 1.0])] {
            let v = na_vista(r, caixa, giro);
            assert!(v.iter().zip(esperado).all(|(a, b): (&f32, f32)| (a - b).abs() < 1e-4), "{giro}: {v:?}");
        }
    }

    #[test]
    fn formulario() {
        let mut d = pdf(1, 300);
        let pagina = paginas(&d)[0];
        let nome = d.add_object(dictionary! { "Type" => "Annot", "Subtype" => "Widget", "FT" => "Tx", "T" => Object::string_literal("nome"), "Rect" => vec![10.into(), 150.into(), 210.into(), 170.into()] });
        let ap = dictionary! { "N" => dictionary! { "Sim" => Object::Null, "Off" => Object::Null } };
        let caixa = d.add_object(dictionary! { "Type" => "Annot", "Subtype" => "Widget", "FT" => "Btn", "T" => Object::string_literal("aceito"), "AP" => ap, "Rect" => vec![10.into(), 100.into(), 24.into(), 114.into()] });
        d.get_dictionary_mut(pagina).unwrap().set("Annots", vec![Object::Reference(nome), Object::Reference(caixa)]);
        let cat = d.trailer.get(b"Root").unwrap().as_reference().unwrap();
        d.get_dictionary_mut(cat).unwrap().set("AcroForm", dictionary! { "Fields" => vec![Object::Reference(nome), Object::Reference(caixa)] });

        let c = campos(&d);
        assert_eq!(c.len(), 2);
        preencher(&mut d, &c[0], "João (teste)").unwrap();
        marcar(&mut d, &c[1]).unwrap();
        let mut l = reler(&mut d);
        let c = campos(&l);
        assert_eq!(c[0].valor, "João (teste)");
        assert_eq!(c[1].tipo, Tipo::Marca { ligado: true, estado: b"Sim".to_vec() });
        marcar(&mut l, &c[1]).unwrap();
        assert!(matches!(campos(&l)[1].tipo, Tipo::Marca { ligado: false, .. }));
    }

    #[test]
    fn senha_aes_256() {
        use lopdf::encryption::crypt_filters::{Aes256CryptFilter, CryptFilter};
        use lopdf::{EncryptionState, EncryptionVersion, Permissions};
        let arq = std::env::temp_dir().join(format!("wacos-pv-senha-{}.pdf", std::process::id()));
        let mut d = pdf(2, 100);
        d.trailer.set("ID", Object::Array(vec![Object::string_literal("0123456789abcdef"), Object::string_literal("0123456789abcdef")]));
        let filtro: std::sync::Arc<dyn CryptFilter> = std::sync::Arc::new(Aes256CryptFilter);
        let estado = EncryptionState::try_from(EncryptionVersion::V5 {
            encrypt_metadata: true,
            crypt_filters: std::collections::BTreeMap::from([(b"StdCF".to_vec(), filtro)]),
            file_encryption_key: &[7u8; 32],
            stream_filter: b"StdCF".to_vec(),
            string_filter: b"StdCF".to_vec(),
            owner_password: "dono",
            user_password: "wacos",
            permissions: Permissions::all(),
        })
        .unwrap();
        d.encrypt(&estado).unwrap();
        d.save(&arq).unwrap();
        assert!(matches!(decifrar(&arq, ""), Cifra::Senha));
        assert!(matches!(decifrar(&arq, "errada"), Cifra::Senha));
        let Cifra::Aberto(b) = decifrar(&arq, "wacos") else { panic!("não abriu") };
        let claro = Document::load_mem(&b).unwrap();
        assert!(!claro.is_encrypted());
        assert_eq!(claro.get_pages().len(), 2);
        let _ = std::fs::remove_file(&arq);
    }
}
