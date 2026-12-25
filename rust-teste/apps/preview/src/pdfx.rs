//! O resto do que a Pré-Visualização faz no PDF: gravar a marcação como anotações de verdade, ocultar (o texto some
//! do arquivo, não fica debaixo de um retângulo), links, sumário, lista de anotações, imagens como páginas, extrair,
//! senha e reduzir o tamanho. Só o lopdf, sem nada do Windows (testado abaixo).

use std::collections::{BTreeMap, BTreeSet};

use lopdf::content::Content;
use lopdf::{dictionary, Dictionary, Document, Object, ObjectId, Stream};

use super::paginas::{achatar, herdado, montar, numeros, na_vista, paginas, para_pdf, resolver, texto, Erro};

fn e<T: std::fmt::Display>(x: T) -> Erro {
    x.to_string()
}
fn real(v: f32) -> Object {
    Object::Real(v as _)
}
fn reais(v: &[f32]) -> Object {
    Object::Array(v.iter().map(|&x| real(x)).collect())
}

// ------------------------------------------------------------------ a página como é vista

/// a caixa visível e o giro da página
fn caixa_giro(d: &Document, id: ObjectId) -> ([f32; 4], i64) {
    let caixa = herdado(d, id, b"CropBox").and_then(|o| numeros(d, o)).or_else(|| herdado(d, id, b"MediaBox").and_then(|o| numeros(d, o))).unwrap_or([0.0, 0.0, 612.0, 792.0]);
    let giro = herdado(d, id, b"Rotate").and_then(|o| resolver(d, o).as_i64().ok()).unwrap_or(0).rem_euclid(360);
    (caixa, giro)
}

/// largura e altura em pontos, como a página aparece
pub fn tamanho_visto(d: &Document, i: usize) -> (f32, f32) {
    let Some(&id) = paginas(d).get(i) else { return (612.0, 792.0) };
    let (c, g) = caixa_giro(d, id);
    let (w, h) = (c[2] - c[0], c[3] - c[1]);
    if g % 180 == 0 {
        (w, h)
    } else {
        (h, w)
    }
}

/// a matriz que leva um ponto da vista (origem em cima, largura `largura`) para o espaço do PDF
fn matriz(caixa: [f32; 4], giro: i64, largura: f32) -> [f32; 6] {
    let (cw, ch) = (caixa[2] - caixa[0], caixa[3] - caixa[1]);
    let s = if giro % 180 == 0 { cw } else { ch } / largura.max(1.0);
    let [x0, y0, x1, y1] = caixa;
    match giro {
        90 => [0.0, s, s, 0.0, x0, y0],
        180 => [-s, 0.0, 0.0, s, x1, y0],
        270 => [0.0, -s, -s, 0.0, x1, y1],
        _ => [s, 0.0, 0.0, -s, x0, y1],
    }
}
fn aplicar(m: &[f32; 6], x: f32, y: f32) -> (f32, f32) {
    (m[0] * x + m[2] * y + m[4], m[1] * x + m[3] * y + m[5])
}

// ------------------------------------------------------------------ anotações

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Especie {
    Tinta,
    MarcaTexto,
    Retangulo,
    Oval,
    Seta,
    Linha,
    Texto,
    Destaque,
    Sublinhado,
    Riscado,
    Nota,
    Figura,
}

/// uma figura colada: BGRA pré-multiplicado
#[derive(Clone)]
pub struct Figura {
    pub w: u32,
    pub h: u32,
    pub bgra: Vec<u8>,
}

#[derive(Clone)]
pub struct Marca {
    pub pagina: usize,
    pub especie: Especie,
    pub cor: [f32; 3],
    /// nas medidas da vista: traço (os pontos), formas (dois cantos), texto e nota (um), destaque (pares de cantos)
    pub pontos: Vec<(f32, f32)>,
    /// largura e altura da página nas mesmas medidas
    pub vista: (f32, f32),
    pub traco: f32,
    pub corpo: f32,
    pub texto: String,
    pub figura: Option<std::rc::Rc<Figura>>,
}

/// um byte WinAnsi para o caractere (a Helvetica padrão não tem mais que isso)
pub fn winansi(c: char) -> Option<u8> {
    Some(match c {
        '\u{20AC}' => 0x80,
        '\u{2026}' => 0x85,
        '\u{2018}' => 0x91,
        '\u{2019}' => 0x92,
        '\u{201C}' => 0x93,
        '\u{201D}' => 0x94,
        '\u{2022}' => 0x95,
        '\u{2013}' => 0x96,
        '\u{2014}' => 0x97,
        '\u{2122}' => 0x99,
        c if (c as u32) < 0x80 || (0xA0..256).contains(&(c as u32)) => c as u32 as u8,
        _ => return None,
    })
}

/// põe (nome, BGRA) como imagem no documento; com transparência vai junto a máscara
pub fn imagem_xobject(d: &mut Document, w: u32, h: u32, bgra: &[u8]) -> ObjectId {
    let n = w as usize * h as usize;
    let mut rgb = Vec::with_capacity(n * 3);
    let mut alfa = Vec::with_capacity(n);
    for p in bgra.chunks_exact(4).take(n) {
        let a = p[3] as u32;
        let reta = |v: u8| if a == 0 { 0 } else { ((v as u32 * 255 + a / 2) / a).min(255) as u8 };
        rgb.extend([reta(p[2]), reta(p[1]), reta(p[0])]);
        alfa.push(p[3]);
    }
    let mut dic = dictionary! {
        "Type" => "XObject", "Subtype" => "Image", "Width" => w as i64, "Height" => h as i64,
        "ColorSpace" => "DeviceRGB", "BitsPerComponent" => 8,
    };
    if alfa.iter().any(|&a| a != 255) {
        let mut m = Stream::new(
            dictionary! { "Type" => "XObject", "Subtype" => "Image", "Width" => w as i64, "Height" => h as i64, "ColorSpace" => "DeviceGray", "BitsPerComponent" => 8 },
            alfa,
        );
        let _ = m.compress();
        let id = d.add_object(m);
        dic.set("SMask", id);
    }
    let mut s = Stream::new(dic, rgb);
    let _ = s.compress();
    d.add_object(s)
}

fn retangulo_de(p: &[(f32, f32)]) -> (f32, f32, f32, f32) {
    p.iter().fold((f32::MAX, f32::MAX, f32::MIN, f32::MIN), |c, &(x, y)| (c.0.min(x), c.1.min(y), c.2.max(x), c.3.max(y)))
}

/// grava as marcas como anotações com aparência própria (o que o Windows, o Mac e o navegador mostram)
pub fn anotar(d: &mut Document, marcas: &[Marca], autor: &str, data: &str) -> Result<(), Erro> {
    let ids = paginas(d);
    let helv = d.add_object(dictionary! { "Type" => "Font", "Subtype" => "Type1", "BaseFont" => "Helvetica", "Encoding" => "WinAnsiEncoding" });
    for (n, m) in marcas.iter().enumerate() {
        let Some(&pid) = ids.get(m.pagina) else { continue };
        if m.pontos.is_empty() {
            continue;
        }
        let (caixa, giro) = caixa_giro(d, pid);
        let mt = matriz(caixa, giro, m.vista.0);
        let escala = (mt[0].abs() + mt[1].abs()).max(1e-4);
        let p0 = m.pontos[0];
        let p1 = *m.pontos.last().unwrap_or(&p0);
        let (mut x0, mut y0, mut x1, mut y1) = retangulo_de(&m.pontos);
        let [r, g, b] = m.cor;
        let linhas: Vec<&str> = m.texto.split('\n').collect();
        let mut c = String::new();
        let mut extg = false;
        let mut dic = dictionary! { "Type" => "Annot", "F" => 4, "C" => reais(&m.cor) };
        let usuario = |p: (f32, f32)| aplicar(&mt, p.0, p.1);
        let lista = |v: &[(f32, f32)]| Object::Array(v.iter().flat_map(|&p| {
            let q = usuario(p);
            [real(q.0), real(q.1)]
        }).collect());
        let mut figura = None;
        let subtipo = match m.especie {
            Especie::Tinta | Especie::MarcaTexto => {
                let larg = if m.especie == Especie::MarcaTexto { m.traco.max(12.0) } else { m.traco };
                if m.especie == Especie::MarcaTexto {
                    extg = true;
                }
                c += &format!("{r} {g} {b} RG {larg} w 1 J 1 j {} {} m ", p0.0, p0.1);
                for q in &m.pontos[1..] {
                    c += &format!("{} {} l ", q.0, q.1);
                }
                if m.pontos.len() == 1 {
                    c += &format!("{} {} l ", p0.0 + 0.1, p0.1);
                }
                c += "S";
                (x0, y0, x1, y1) = (x0 - larg, y0 - larg, x1 + larg, y1 + larg);
                dic.set("InkList", vec![lista(&m.pontos)]);
                dic.set("BS", dictionary! { "W" => real(larg * escala) });
                "Ink"
            }
            Especie::Retangulo | Especie::Oval => {
                let (w, h) = (x1 - x0, y1 - y0);
                c += &format!("{r} {g} {b} RG {} w ", m.traco);
                if m.especie == Especie::Retangulo {
                    c += &format!("{x0} {y0} {w} {h} re S");
                } else {
                    let (cx, cy, rx, ry, k) = (x0 + w / 2.0, y0 + h / 2.0, w / 2.0, h / 2.0, 0.5523);
                    c += &format!("{} {cy} m ", cx + rx);
                    c += &format!("{} {} {} {} {cx} {} c ", cx + rx, cy + ry * k, cx + rx * k, cy + ry, cy + ry);
                    c += &format!("{} {} {} {} {} {cy} c ", cx - rx * k, cy + ry, cx - rx, cy + ry * k, cx - rx);
                    c += &format!("{} {} {} {} {cx} {} c ", cx - rx, cy - ry * k, cx - rx * k, cy - ry, cy - ry);
                    c += &format!("{} {} {} {} {} {cy} c S", cx + rx * k, cy - ry, cx + rx, cy - ry * k, cx + rx);
                }
                (x0, y0, x1, y1) = (x0 - m.traco, y0 - m.traco, x1 + m.traco, y1 + m.traco);
                dic.set("BS", dictionary! { "W" => real(m.traco * escala) });
                if m.especie == Especie::Retangulo {
                    "Square"
                } else {
                    "Circle"
                }
            }
            Especie::Seta | Especie::Linha => {
                c += &format!("{r} {g} {b} RG {} w 1 J 1 j {} {} m {} {} l ", m.traco, p0.0, p0.1, p1.0, p1.1);
                let mut folga = m.traco;
                if m.especie == Especie::Seta {
                    let ang = (p1.1 - p0.1).atan2(p1.0 - p0.0);
                    let l = 11.0 + m.traco;
                    for s in [0.5f32, -0.5] {
                        c += &format!("{} {} m {} {} l ", p1.0, p1.1, p1.0 - l * (ang + s).cos(), p1.1 - l * (ang + s).sin());
                    }
                    folga += l;
                    dic.set("LE", vec![Object::Name(b"None".to_vec()), Object::Name(b"OpenArrow".to_vec())]);
                }
                c += "S";
                (x0, y0, x1, y1) = (x0 - folga, y0 - folga, x1 + folga, y1 + folga);
                dic.set("L", lista(&[p0, p1]));
                dic.set("BS", dictionary! { "W" => real(m.traco * escala) });
                "Line"
            }
            Especie::Texto => {
                c += &format!("{r} {g} {b} rg BT /Helv {} Tf ", m.corpo);
                let mut larg = 0f32;
                for (k, l) in linhas.iter().enumerate() {
                    c += &format!("1 0 0 -1 {} {} Tm <", p0.0, p0.1 + m.corpo * (0.92 + k as f32 * 1.2));
                    for ch in l.chars() {
                        c += &format!("{:02X}", winansi(ch).unwrap_or(b'?'));
                    }
                    c += "> Tj ";
                    larg = larg.max(l.chars().count() as f32 * m.corpo * 0.62);
                }
                c += "ET";
                (x0, y0, x1, y1) = (p0.0, p0.1, p0.0 + larg.max(m.corpo), p0.1 + m.corpo * 1.2 * linhas.len() as f32 + m.corpo * 0.2);
                dic.set("DA", Object::string_literal(format!("/Helv {:.1} Tf {r} {g} {b} rg", m.corpo * escala)));
                dic.set("Contents", para_pdf(&m.texto));
                dic.remove(b"C");
                "FreeText"
            }
            Especie::Destaque | Especie::Sublinhado | Especie::Riscado => {
                let mut quads = Vec::new();
                for par in m.pontos.chunks_exact(2) {
                    let (a, z) = (par[0], par[1]);
                    match m.especie {
                        Especie::Destaque => c += &format!("{r} {g} {b} rg {} {} {} {} re f ", a.0, a.1, z.0 - a.0, z.1 - a.1),
                        Especie::Sublinhado => c += &format!("{r} {g} {b} RG 1.2 w {} {} m {} {} l S ", a.0, z.1, z.0, z.1),
                        _ => c += &format!("{r} {g} {b} RG 1.2 w {} {} m {} {} l S ", a.0, (a.1 + z.1) / 2.0, z.0, (a.1 + z.1) / 2.0),
                    }
                    quads.extend([(a.0, a.1), (z.0, a.1), (a.0, z.1), (z.0, z.1)]);
                }
                (x0, y0, x1, y1) = (x0 - 1.0, y0 - 1.0, x1 + 1.0, y1 + 2.0);
                dic.set("QuadPoints", lista(&quads));
                extg = m.especie == Especie::Destaque;
                match m.especie {
                    Especie::Destaque => "Highlight",
                    Especie::Sublinhado => "Underline",
                    _ => "StrikeOut",
                }
            }
            Especie::Nota => {
                let l = 18.0;
                c += &format!("1 0.84 0.2 rg 0.55 0.45 0 RG 0.8 w {} {} {l} {l} re B ", p0.0, p0.1);
                for k in 1..4 {
                    let y = p0.1 + k as f32 * 4.5;
                    c += &format!("{} {y} m {} {y} l S ", p0.0 + 4.0, p0.0 + l - 4.0);
                }
                (x0, y0, x1, y1) = (p0.0 - 1.0, p0.1 - 1.0, p0.0 + l + 1.0, p0.1 + l + 1.0);
                dic.set("Contents", para_pdf(&m.texto));
                dic.set("Name", "Note");
                "Text"
            }
            Especie::Figura => {
                let Some(f) = &m.figura else { continue };
                let id = imagem_xobject(d, f.w, f.h, &f.bgra);
                c += &format!("{} 0 0 {} {x0} {} cm /Im Do", x1 - x0, -(y1 - y0), y1);
                figura = Some(id);
                dic.remove(b"C");
                "Stamp"
            }
        };
        // a caixa em coordenadas do PDF
        let cantos = [usuario((x0, y0)), usuario((x1, y0)), usuario((x0, y1)), usuario((x1, y1))];
        let area = cantos.iter().fold([f32::MAX, f32::MAX, f32::MIN, f32::MIN], |a, p| [a[0].min(p.0), a[1].min(p.1), a[2].max(p.0), a[3].max(p.1)]);
        let mut recursos = dictionary! { "Font" => dictionary! { "Helv" => helv } };
        if extg {
            let gs = dictionary! { "Type" => "ExtGState", "ca" => real(0.4), "CA" => real(0.4), "BM" => "Multiply" };
            recursos.set("ExtGState", dictionary! { "GS" => gs });
        }
        if let Some(id) = figura {
            recursos.set("XObject", dictionary! { "Im" => id });
        }
        let fluxo = format!("q {} {} {} {} {} {} cm {}{c} Q", mt[0], mt[1], mt[2], mt[3], mt[4], mt[5], if extg { "/GS gs " } else { "" });
        let ap = d.add_object(Stream::new(
            dictionary! { "Type" => "XObject", "Subtype" => "Form", "BBox" => reais(&area), "Resources" => recursos },
            fluxo.into_bytes(),
        ));
        dic.set("Subtype", subtipo);
        dic.set("Rect", reais(&area));
        dic.set("AP", dictionary! { "N" => ap });
        dic.set("P", pid);
        dic.set("M", Object::string_literal(data));
        dic.set("NM", Object::string_literal(format!("wacos-{data}-{n}")));
        if !autor.is_empty() {
            dic.set("T", para_pdf(autor));
        }
        let aid = d.add_object(dic);
        let mut lista_de = anotacoes_da(d, pid);
        lista_de.push(Object::Reference(aid));
        d.get_dictionary_mut(pid).map_err(e)?.set("Annots", lista_de);
    }
    Ok(())
}

fn anotacoes_da(d: &Document, pid: ObjectId) -> Vec<Object> {
    d.get_object(pid).ok().and_then(|o| o.as_dict().ok()).and_then(|p| p.get(b"Annots").ok()).and_then(|a| resolver(d, a).as_array().ok()).cloned().unwrap_or_default()
}

#[derive(Clone, Debug)]
pub struct Anotacao {
    pub pagina: usize,
    pub id: ObjectId,
    pub tipo: String,
    pub texto: String,
    pub autor: String,
    /// em frações da página como é vista
    pub area: [f32; 4],
}

/// as anotações que se veem (sem campos de formulário, links nem os balões)
pub fn anotacoes(d: &Document) -> Vec<Anotacao> {
    let mut v = Vec::new();
    for (pagina, pid) in paginas(d).into_iter().enumerate() {
        let (caixa, giro) = caixa_giro(d, pid);
        for a in anotacoes_da(d, pid) {
            let Ok(id) = a.as_reference() else { continue };
            let Ok(w) = d.get_object(id).and_then(Object::as_dict) else { continue };
            let tipo = w.get(b"Subtype").and_then(Object::as_name).map(|n| String::from_utf8_lossy(n).into_owned()).unwrap_or_default();
            if matches!(tipo.as_str(), "" | "Widget" | "Link" | "Popup") {
                continue;
            }
            let Some(r) = w.get(b"Rect").ok().and_then(|r| numeros(d, r)) else { continue };
            let campo = |k: &[u8]| w.get(k).map(|o| texto(resolver(d, o))).unwrap_or_default();
            v.push(Anotacao { pagina, id, tipo, texto: campo(b"Contents"), autor: campo(b"T"), area: na_vista(r, caixa, giro) });
        }
    }
    v
}

fn tirar_anotacoes(d: &mut Document, fora: impl Fn(ObjectId, &Dictionary) -> bool) -> usize {
    let mut n = 0;
    for pid in paginas(d) {
        let lista = anotacoes_da(d, pid);
        if lista.is_empty() {
            continue;
        }
        let fica: Vec<Object> = lista
            .iter()
            .filter(|a| {
                let Ok(id) = a.as_reference() else { return true };
                let Ok(w) = d.get_object(id).and_then(Object::as_dict) else { return true };
                !fora(id, w)
            })
            .cloned()
            .collect();
        if fica.len() != lista.len() {
            n += lista.len() - fica.len();
            if let Ok(p) = d.get_dictionary_mut(pid) {
                p.set("Annots", fica);
            }
        }
    }
    d.prune_objects();
    n
}

/// apaga as anotações escolhidas (e os balões delas)
pub fn apagar_anotacoes(d: &mut Document, ids: &[ObjectId]) -> usize {
    tirar_anotacoes(d, |id, w| {
        ids.contains(&id) || (w.get(b"Subtype").and_then(Object::as_name).ok() == Some(b"Popup") && w.get(b"Parent").and_then(Object::as_reference).is_ok_and(|p| ids.contains(&p)))
    })
}

pub fn apagar_links(d: &mut Document) -> usize {
    tirar_anotacoes(d, |_, w| w.get(b"Subtype").and_then(Object::as_name).ok() == Some(b"Link"))
}

// ------------------------------------------------------------------ links e sumário

#[derive(Clone, Debug, PartialEq)]
pub enum Alvo {
    Pagina(usize),
    Endereco(String),
}

#[derive(Clone, Debug)]
pub struct Ligacao {
    pub pagina: usize,
    pub area: [f32; 4],
    pub alvo: Alvo,
}

/// procura um nome na árvore de nomes dos destinos
fn na_arvore<'a>(d: &'a Document, no: &'a Dictionary, nome: &[u8], fundo: u32) -> Option<&'a Object> {
    if let Some(v) = no.get(b"Names").ok().and_then(|n| resolver(d, n).as_array().ok()) {
        for par in v.chunks_exact(2) {
            if resolver(d, &par[0]).as_str().ok() == Some(nome) {
                return Some(&par[1]);
            }
        }
    }
    let filhos = no.get(b"Kids").ok().and_then(|k| resolver(d, k).as_array().ok())?;
    if fundo > 24 {
        return None;
    }
    filhos.iter().find_map(|k| na_arvore(d, resolver(d, k).as_dict().ok()?, nome, fundo + 1))
}

/// a página de um destino (vetor, nome ou dicionário com /D)
fn destino(d: &Document, o: &Object, ids: &[ObjectId], fundo: u32) -> Option<usize> {
    if fundo > 4 {
        return None;
    }
    match resolver(d, o) {
        Object::Array(a) => match a.first()? {
            Object::Reference(r) => ids.iter().position(|x| x == r),
            Object::Integer(n) => Some(*n as usize).filter(|&n| n < ids.len()),
            _ => None,
        },
        Object::Dictionary(dic) => destino(d, dic.get(b"D").ok()?, ids, fundo + 1),
        o @ (Object::Name(_) | Object::String(..)) => {
            let nome = o.as_name().or_else(|_| o.as_str()).ok()?;
            let cat = d.catalog().ok()?;
            if let Some(v) = cat.get(b"Dests").ok().and_then(|x| resolver(d, x).as_dict().ok()).and_then(|x| x.get(nome).ok()) {
                return destino(d, v, ids, fundo + 1);
            }
            let arvore = resolver(d, cat.get(b"Names").ok()?).as_dict().ok()?;
            let dests = resolver(d, arvore.get(b"Dests").ok()?).as_dict().ok()?;
            destino(d, na_arvore(d, dests, nome, 0)?, ids, fundo + 1)
        }
        _ => None,
    }
}

fn alvo(d: &Document, w: &Dictionary, ids: &[ObjectId]) -> Option<Alvo> {
    if let Ok(x) = w.get(b"Dest") {
        return destino(d, x, ids, 0).map(Alvo::Pagina);
    }
    let a = resolver(d, w.get(b"A").ok()?).as_dict().ok()?;
    match a.get(b"S").and_then(Object::as_name).ok()? {
        b"GoTo" => destino(d, a.get(b"D").ok()?, ids, 0).map(Alvo::Pagina),
        b"URI" => Some(Alvo::Endereco(String::from_utf8_lossy(resolver(d, a.get(b"URI").ok()?).as_str().ok()?).into_owned())),
        _ => None,
    }
}

pub fn ligacoes(d: &Document) -> Vec<Ligacao> {
    let ids = paginas(d);
    let mut v = Vec::new();
    for (pagina, &pid) in ids.iter().enumerate() {
        let (caixa, giro) = caixa_giro(d, pid);
        for a in anotacoes_da(d, pid) {
            let Ok(w) = resolver(d, &a).as_dict() else { continue };
            if w.get(b"Subtype").and_then(Object::as_name).ok() != Some(b"Link") {
                continue;
            }
            let Some(r) = w.get(b"Rect").ok().and_then(|r| numeros(d, r)) else { continue };
            if let Some(alvo) = alvo(d, w, &ids) {
                v.push(Ligacao { pagina, area: na_vista(r, caixa, giro), alvo });
            }
        }
    }
    v
}

/// o sumário do PDF: (nível, título, página)
pub fn sumario(d: &Document) -> Vec<(usize, String, Option<usize>)> {
    let ids = paginas(d);
    let mut v = Vec::new();
    let mut vistos = BTreeSet::new();
    let Some(primeiro) = d
        .catalog()
        .ok()
        .and_then(|c| c.get(b"Outlines").ok())
        .and_then(|o| resolver(d, o).as_dict().ok())
        .and_then(|o| o.get(b"First").and_then(Object::as_reference).ok())
    else {
        return v;
    };
    let mut pilha = vec![(primeiro, 0usize)];
    while let Some((id, nivel)) = pilha.pop() {
        if !vistos.insert(id) || v.len() >= 4000 {
            continue;
        }
        let Ok(item) = d.get_object(id).and_then(Object::as_dict) else { continue };
        let titulo = item.get(b"Title").map(|t| texto(resolver(d, t))).unwrap_or_default();
        v.push((nivel, titulo, alvo(d, item, &ids).and_then(|a| match a {
            Alvo::Pagina(p) => Some(p),
            _ => None,
        })));
        if let Ok(n) = item.get(b"Next").and_then(Object::as_reference) {
            pilha.push((n, nivel));
        }
        if let Ok(f) = item.get(b"First").and_then(Object::as_reference) {
            if nivel < 12 {
                pilha.push((f, nivel + 1));
            }
        }
    }
    v
}

// ------------------------------------------------------------------ tirar páginas sem deixar rastro

fn trocar(o: &mut Object, fora: &BTreeSet<ObjectId>) {
    match o {
        Object::Reference(r) if fora.contains(r) => *o = Object::Null,
        Object::Array(a) => a.iter_mut().for_each(|x| trocar(x, fora)),
        Object::Dictionary(d) => d.iter_mut().for_each(|(_, x)| trocar(x, fora)),
        Object::Stream(s) => s.dict.iter_mut().for_each(|(_, x)| trocar(x, fora)),
        _ => {}
    }
}

/// antes de tirar páginas da árvore: nada mais (sumário, links, formulário) pode apontar para elas, senão o
/// conteúdo continua dentro do arquivo
pub fn esquecer_paginas(d: &mut Document, saem: &[ObjectId]) {
    let fora: BTreeSet<ObjectId> = saem.iter().copied().collect();
    let widgets: BTreeSet<ObjectId> = saem.iter().flat_map(|&p| anotacoes_da(d, p)).filter_map(|a| a.as_reference().ok()).collect();
    tirar_campos(d, &widgets);
    for o in d.objects.values_mut() {
        trocar(o, &fora);
    }
}

/// tira do formulário os campos desenhados por esses widgets (o valor preenchido também é conteúdo da página)
fn tirar_campos(d: &mut Document, widgets: &BTreeSet<ObjectId>) {
    if widgets.is_empty() {
        return;
    }
    // pais que ficam sem nenhum filho também saem
    let mut fora = widgets.clone();
    for _ in 0..8 {
        let mut novos = Vec::new();
        for (&id, o) in &d.objects {
            let Ok(dic) = o.as_dict() else { continue };
            if fora.contains(&id) || !dic.has(b"Kids") || dic.has(b"Type") {
                continue;
            }
            let Ok(k) = dic.get(b"Kids").and_then(Object::as_array) else { continue };
            if !k.is_empty() && k.iter().all(|x| x.as_reference().is_ok_and(|r| fora.contains(&r))) {
                novos.push(id);
            }
        }
        if novos.is_empty() {
            break;
        }
        fora.extend(novos);
    }
    for o in d.objects.values_mut() {
        if let Object::Dictionary(dic) = o {
            for k in [&b"Fields"[..], b"Kids", b"CO"] {
                if let Ok(Object::Array(a)) = dic.get_mut(k) {
                    a.retain(|x| !x.as_reference().is_ok_and(|r| fora.contains(&r)));
                }
            }
            if let Ok(Object::Dictionary(f)) = dic.get_mut(b"AcroForm") {
                if let Ok(Object::Array(a)) = f.get_mut(b"Fields") {
                    a.retain(|x| !x.as_reference().is_ok_and(|r| fora.contains(&r)));
                }
            }
        }
    }
    for id in fora {
        d.objects.remove(&id);
    }
}

/// um documento novo só com as páginas escolhidas, sem sobras das outras
pub fn extrair(d: &Document, escolhidas: &[usize]) -> Result<Document, Erro> {
    let mut o = d.clone();
    achatar(&mut o);
    let todas = paginas(&o);
    let ficam: Vec<ObjectId> = escolhidas.iter().filter_map(|&i| todas.get(i).copied()).collect();
    if ficam.is_empty() {
        return Err("página".into());
    }
    let saem: Vec<ObjectId> = todas.iter().copied().filter(|p| !ficam.contains(p)).collect();
    if let Ok(root) = o.trailer.get(b"Root").and_then(Object::as_reference) {
        if let Ok(c) = o.get_dictionary_mut(root) {
            for k in [&b"Outlines"[..], b"Names", b"Dests", b"OpenAction", b"StructTreeRoot", b"MarkInfo", b"PageLabels", b"Threads", b"Metadata"] {
                c.remove(k);
            }
        }
    }
    esquecer_paginas(&mut o, &saem);
    montar(&mut o, ficam)?;
    Ok(o)
}

// ------------------------------------------------------------------ ocultar

/// os XObjects que o conteúdo desenha (também os de dentro das formas)
fn usados(d: &Document, conteudo: &[u8], recursos: Option<&Dictionary>, v: &mut BTreeSet<ObjectId>, fundo: u32) {
    let Some(x) = recursos.and_then(|r| r.get(b"XObject").ok()).and_then(|x| resolver(d, x).as_dict().ok()) else { return };
    let Ok(c) = Content::decode(conteudo) else {
        // conteúdo que não se lê: vale tudo o que ele pode usar
        v.extend(x.iter().filter_map(|(_, o)| o.as_reference().ok()));
        return;
    };
    for op in c.operations.iter().filter(|o| o.operator == "Do") {
        let Some(id) = op.operands.first().and_then(|n| n.as_name().ok()).and_then(|n| x.get(n).ok()).and_then(|o| o.as_reference().ok()) else { continue };
        if !v.insert(id) || fundo > 8 {
            continue;
        }
        let Ok(s) = d.get_object(id).and_then(Object::as_stream) else { continue };
        if s.dict.get(b"Subtype").and_then(Object::as_name).ok() == Some(b"Form") {
            let dentro = s.get_plain_content().unwrap_or_default();
            let r = s.dict.get(b"Resources").ok().and_then(|r| resolver(d, r).as_dict().ok()).or(recursos);
            usados(d, &dentro, r, v, fundo + 1);
        }
    }
}

fn usados_na_pagina(d: &Document, pid: ObjectId) -> BTreeSet<ObjectId> {
    let mut v = BTreeSet::new();
    let r = herdado(d, pid, b"Resources").and_then(|r| resolver(d, r).as_dict().ok());
    usados(d, &d.get_page_content(pid), r, &mut v, 0);
    v
}

fn tirar_referencias(o: &mut Object, fora: &BTreeSet<ObjectId>) {
    match o {
        Object::Array(a) => a.iter_mut().for_each(|x| tirar_referencias(x, fora)),
        Object::Dictionary(d) => tirar_do_dic(d, fora),
        Object::Stream(s) => tirar_do_dic(&mut s.dict, fora),
        _ => {}
    }
}
fn tirar_do_dic(d: &mut Dictionary, fora: &BTreeSet<ObjectId>) {
    let nomes: Vec<Vec<u8>> = d.iter().filter(|(_, x)| x.as_reference().is_ok_and(|r| fora.contains(&r))).map(|(k, _)| k.clone()).collect();
    for n in nomes {
        d.remove(&n);
    }
    d.iter_mut().for_each(|(_, x)| tirar_referencias(x, fora));
}

/// as anotações da página `i` que podem continuar depois da tarja: as que não encostam em nenhuma (`tarjas` em frações
/// da vista, de cima para baixo). Só numa página sem giro e com a caixa na origem, onde os números delas seguem valendo;
/// nas outras, todas viram parte da foto
pub fn fora_das_tarjas(d: &Document, i: usize, tarjas: &[[f32; 4]]) -> Vec<ObjectId> {
    let Some(&pid) = paginas(d).get(i) else { return Vec::new() };
    let ([x0, y0, w, h], 0) = caixa_giro(d, pid) else { return Vec::new() };
    if x0 != 0.0 || y0 != 0.0 {
        return Vec::new();
    }
    let fora = |id: &ObjectId| {
        let Ok(a) = d.get_object(*id).and_then(Object::as_dict) else { return false };
        let Some(r) = a.get(b"Rect").ok().and_then(|o| numeros(d, o)) else { return false };
        let widget = a.get(b"Subtype").and_then(Object::as_name).ok() == Some(b"Widget");
        let (esq, dir) = (r[0].min(r[2]) / w, r[0].max(r[2]) / w);
        let (topo, base) = (1.0 - r[1].max(r[3]) / h, 1.0 - r[1].min(r[3]) / h);
        !widget && tarjas.iter().all(|t| dir < t[0].min(t[2]) || esq > t[0].max(t[2]) || base < t[1].min(t[3]) || topo > t[1].max(t[3]))
    };
    anotacoes_da(d, pid).iter().filter_map(|a| a.as_reference().ok()).filter(fora).collect()
}

/// tira da página `i` as anotações `quais` (para fotografá-la sem as que continuam por cima)
pub fn esconder_anotacoes(d: &mut Document, i: usize, quais: &[ObjectId]) {
    let Some(&pid) = paginas(d).get(i) else { return };
    let ficam: Vec<Object> = anotacoes_da(d, pid).into_iter().filter(|a| !a.as_reference().is_ok_and(|r| quais.contains(&r))).collect();
    if let Ok(p) = d.get_dictionary_mut(pid) {
        p.set("Annots", ficam);
    }
}

/// troca a página `i` por uma foto dela (`jpeg` já com as tarjas): o texto, as imagens, os campos e as anotações que
/// estavam debaixo saem do arquivo. As anotações em `ficam` (de `fora_das_tarjas`) continuam
pub fn ocultar(d: &mut Document, i: usize, jpeg: Vec<u8>, w_px: u32, h_px: u32, ficam: &[ObjectId]) -> Result<(), Erro> {
    achatar(d);
    let (w, h) = tamanho_visto(d, i);
    let pid = *paginas(d).get(i).ok_or("página")?;
    let antes = usados_na_pagina(d, pid);
    let widgets: BTreeSet<ObjectId> = anotacoes_da(d, pid)
        .iter()
        .filter_map(|a| a.as_reference().ok())
        .filter(|&id| d.get_object(id).and_then(Object::as_dict).is_ok_and(|w| w.get(b"Subtype").and_then(Object::as_name).ok() == Some(b"Widget")))
        .collect();
    tirar_campos(d, &widgets);
    let im = d.add_object(Stream::new(
        dictionary! { "Type" => "XObject", "Subtype" => "Image", "Width" => w_px as i64, "Height" => h_px as i64, "ColorSpace" => "DeviceRGB", "BitsPerComponent" => 8, "Filter" => "DCTDecode" },
        jpeg,
    ));
    let conteudo = d.add_object(Stream::new(dictionary! {}, format!("q {w} 0 0 {h} 0 0 cm /Im0 Do Q").into_bytes()));
    let p = d.get_dictionary_mut(pid).map_err(e)?;
    for k in [&b"CropBox"[..], b"BleedBox", b"TrimBox", b"ArtBox", b"Rotate", b"Annots", b"Thumb", b"StructParents", b"AA", b"B", b"PieceInfo", b"Metadata", b"Group", b"UserUnit"] {
        p.remove(k);
    }
    p.set("MediaBox", reais(&[0.0, 0.0, w, h]));
    p.set("Contents", conteudo);
    p.set("Resources", dictionary! { "XObject" => dictionary! { "Im0" => im } });
    if !ficam.is_empty() {
        p.set("Annots", ficam.iter().map(|&id| Object::Reference(id)).collect::<Vec<_>>());
    }
    // a árvore de estrutura guarda o texto das páginas (ActualText, Alt)
    if let Ok(root) = d.trailer.get(b"Root").and_then(Object::as_reference) {
        if let Ok(c) = d.get_dictionary_mut(root) {
            for k in [&b"StructTreeRoot"[..], b"MarkInfo", b"Metadata"] {
                c.remove(k);
            }
        }
    }
    // o que só esta página desenhava some mesmo que esteja numa lista de recursos comum às outras
    let outras: BTreeSet<ObjectId> = paginas(d).into_iter().filter(|&x| x != pid).flat_map(|x| usados_na_pagina(d, x)).collect();
    let segredo: BTreeSet<ObjectId> = antes.difference(&outras).copied().collect();
    if !segredo.is_empty() {
        d.objects.values_mut().for_each(|o| tirar_referencias(o, &segredo));
    }
    d.prune_objects();
    Ok(())
}

// ------------------------------------------------------------------ imagens como páginas

/// um documento vazio
pub fn novo() -> Document {
    let mut d = Document::with_version("1.7");
    let raiz = d.new_object_id();
    d.objects.insert(raiz, Object::Dictionary(dictionary! { "Type" => "Pages", "Kids" => Vec::<Object>::new(), "Count" => 0 }));
    let cat = d.add_object(dictionary! { "Type" => "Catalog", "Pages" => raiz });
    d.trailer.set("Root", cat);
    d
}

pub enum Dados<'a> {
    /// os bytes de um JPEG RGB ou cinza, como estão no arquivo
    Jpeg(&'a [u8], bool),
    Bgra(&'a [u8]),
}

/// acrescenta no fim uma página de `w`x`h` pontos ocupada pela imagem
pub fn pagina_de_imagem(d: &mut Document, dados: Dados, w_px: u32, h_px: u32, w: f32, h: f32) -> Result<(), Erro> {
    let im = match dados {
        Dados::Jpeg(b, cinza) => d.add_object(Stream::new(
            dictionary! { "Type" => "XObject", "Subtype" => "Image", "Width" => w_px as i64, "Height" => h_px as i64, "ColorSpace" => if cinza { "DeviceGray" } else { "DeviceRGB" }, "BitsPerComponent" => 8, "Filter" => "DCTDecode" },
            b.to_vec(),
        )),
        Dados::Bgra(b) => imagem_xobject(d, w_px, h_px, b),
    };
    let conteudo = d.add_object(Stream::new(dictionary! {}, format!("q {w} 0 0 {h} 0 0 cm /Im0 Do Q").into_bytes()));
    let raiz = d.catalog().map_err(e)?.get(b"Pages").and_then(Object::as_reference).map_err(e)?;
    let p = d.add_object(dictionary! {
        "Type" => "Page", "Parent" => raiz, "MediaBox" => reais(&[0.0, 0.0, w, h]), "Contents" => conteudo,
        "Resources" => dictionary! { "XObject" => dictionary! { "Im0" => im } },
    });
    let mut v = paginas(d);
    v.push(p);
    montar(d, v)
}

// ------------------------------------------------------------------ senha e tamanho

/// põe senha (AES-256) no documento; `chave` são 32 bytes aleatórios
pub fn proteger(d: &mut Document, senha: &str, chave: &[u8; 32]) -> Result<(), Erro> {
    use lopdf::encryption::crypt_filters::{Aes256CryptFilter, CryptFilter};
    use lopdf::{EncryptionState, EncryptionVersion, Permissions};
    d.trailer.set("ID", Object::Array(vec![Object::string_literal(chave[..16].to_vec()), Object::string_literal(chave[16..].to_vec())]));
    let filtro: std::sync::Arc<dyn CryptFilter> = std::sync::Arc::new(Aes256CryptFilter);
    let estado = EncryptionState::try_from(EncryptionVersion::V5 {
        encrypt_metadata: true,
        crypt_filters: BTreeMap::from([(b"StdCF".to_vec(), filtro)]),
        file_encryption_key: chave,
        stream_filter: b"StdCF".to_vec(),
        string_filter: b"StdCF".to_vec(),
        owner_password: senha,
        user_password: senha,
        permissions: Permissions::all(),
    })
    .map_err(e)?;
    d.encrypt(&estado).map_err(e)
}

/// Reduzir Tamanho do Arquivo: as fotos JPEG do documento passam por `recodificar` (devolve JPEG RGB menor, largura
/// e altura) e o resto é comprimido. Devolve quantas imagens mudaram.
pub fn reduzir(d: &mut Document, mut recodificar: impl FnMut(&[u8]) -> Option<(Vec<u8>, u32, u32)>) -> usize {
    let ids: Vec<ObjectId> = d.objects.keys().copied().collect();
    let mut n = 0;
    for id in ids {
        let Ok(s) = d.get_object(id).and_then(Object::as_stream) else { continue };
        let dic = &s.dict;
        let nome = |k: &[u8]| dic.get(k).ok().map(|o| resolver(d, o)).and_then(|o| match o {
            Object::Array(a) if a.len() == 1 => a[0].as_name().ok(),
            o => o.as_name().ok(),
        });
        if nome(b"Subtype") != Some(b"Image") || nome(b"Filter") != Some(b"DCTDecode") || dic.has(b"Decode") || dic.has(b"Mask") {
            continue;
        }
        let rgb = match dic.get(b"ColorSpace").ok().map(|o| resolver(d, o)) {
            Some(Object::Name(c)) => c == b"DeviceRGB" || c == b"DeviceGray",
            Some(Object::Array(a)) => {
                a.first().and_then(|x| x.as_name().ok()) == Some(b"ICCBased") && a.get(1).map(|x| resolver(d, x)).and_then(|x| x.as_stream().ok()).and_then(|x| x.dict.get(b"N").and_then(Object::as_i64).ok()) == Some(3)
            }
            _ => false,
        };
        if !rgb {
            continue;
        }
        let Some((novo, w, h)) = recodificar(&s.content) else { continue };
        if novo.len() + 64 >= s.content.len() {
            continue;
        }
        let Ok(Object::Stream(s)) = d.get_object_mut(id) else { continue };
        s.dict.set("Width", w as i64);
        s.dict.set("Height", h as i64);
        s.dict.set("ColorSpace", "DeviceRGB");
        s.dict.set("BitsPerComponent", 8);
        s.dict.set("Filter", "DCTDecode");
        s.dict.remove(b"DecodeParms");
        s.set_content(novo);
        n += 1;
    }
    d.compress();
    d.prune_objects();
    n
}

// ------------------------------------------------------------------ informações

/// os dados do documento para o painel de informações: (chave do Info, valor)
pub fn info(d: &Document) -> Vec<(&'static str, String)> {
    let mut v = vec![("Version", d.version.clone())];
    let dic = d.trailer.get(b"Info").ok().and_then(|o| resolver(d, o).as_dict().ok());
    for k in ["Title", "Author", "Subject", "Keywords", "Creator", "Producer", "CreationDate", "ModDate"] {
        let t = dic.and_then(|x| x.get(k.as_bytes()).ok()).map(|o| texto(resolver(d, o))).unwrap_or_default();
        if !t.is_empty() {
            v.push((k, t));
        }
    }
    v
}

#[cfg(test)]
mod testes {
    use super::*;

    /// duas páginas com texto e uma imagem cada, com os recursos numa lista comum
    fn pdf() -> Document {
        let mut d = novo();
        let raiz = d.catalog().unwrap().get(b"Pages").unwrap().as_reference().unwrap();
        let fonte = d.add_object(dictionary! { "Type" => "Font", "Subtype" => "Type1", "BaseFont" => "Helvetica" });
        let segredo = d.add_object(Stream::new(dictionary! { "Type" => "XObject", "Subtype" => "Image", "Width" => 4, "Height" => 1, "ColorSpace" => "DeviceGray", "BitsPerComponent" => 8 }, b"IMG1".to_vec()));
        let outra = d.add_object(Stream::new(dictionary! { "Type" => "XObject", "Subtype" => "Image", "Width" => 4, "Height" => 1, "ColorSpace" => "DeviceGray", "BitsPerComponent" => 8 }, b"IMG2".to_vec()));
        let comum_ = d.add_object(dictionary! { "Font" => dictionary! { "F1" => fonte }, "XObject" => dictionary! { "A" => segredo, "B" => outra } });
        let kids: Vec<ObjectId> = [("SEGREDO-UM", "A"), ("PUBLICO-DOIS", "B")]
            .iter()
            .map(|(t, x)| {
                let c = d.add_object(Stream::new(dictionary! {}, format!("BT /F1 12 Tf 10 10 Td ({t}) Tj ET /{x} Do").into_bytes()));
                d.add_object(dictionary! { "Type" => "Page", "Parent" => raiz, "MediaBox" => vec![0.into(), 0.into(), 200.into(), 300.into()], "Contents" => c, "Resources" => comum_ })
            })
            .collect();
        montar(&mut d, kids).unwrap();
        d
    }

    fn bytes(d: &mut Document) -> Vec<u8> {
        let mut b = Vec::new();
        d.save_to(&mut b).unwrap();
        b
    }
    /// tudo o que está no arquivo, com os fluxos abertos
    fn tudo(b: &[u8]) -> Vec<u8> {
        let mut o = b.to_vec();
        let d = Document::load_mem(b).unwrap();
        for x in d.objects.values() {
            if let Object::Stream(s) = x {
                o.extend(s.get_plain_content().unwrap_or_default());
            }
        }
        o
    }
    fn tem(b: &[u8], x: &str) -> bool {
        b.windows(x.len()).any(|w| w == x.as_bytes())
    }

    #[test]
    fn ocultar_tira_do_arquivo() {
        let mut d = pdf();
        // duas notas: uma fora da tarja (fica) e uma debaixo dela (sai)
        let pid = paginas(&d)[0];
        let nota = |d: &mut Document, t: &str, y: i64| d.add_object(dictionary! { "Type" => "Annot", "Subtype" => "Text", "Contents" => Object::string_literal(t), "Rect" => vec![10.into(), y.into(), 30.into(), (y + 20).into()] });
        let (fica, sai) = (nota(&mut d, "NOTA-FICA", 250), nota(&mut d, "NOTA-SAI", 10));
        d.get_dictionary_mut(pid).unwrap().set("Annots", vec![Object::Reference(fica), Object::Reference(sai)]);
        let ficam = fora_das_tarjas(&d, 0, &[[0.0, 0.8, 1.0, 1.0]]);
        assert_eq!(ficam, vec![fica]);
        ocultar(&mut d, 0, vec![0xFF, 0xD8, 0xFF, 0xD9], 10, 15, &ficam).unwrap();
        let t = tudo(&bytes(&mut d));
        assert!(!tem(&t, "SEGREDO-UM") && !tem(&t, "IMG1") && !tem(&t, "NOTA-SAI"));
        assert!(tem(&t, "NOTA-FICA"));
        assert!(tem(&t, "PUBLICO-DOIS") && tem(&t, "IMG2"));
    }

    #[test]
    fn extrair_e_apagar_nao_deixam_a_outra() {
        let mut d = pdf();
        // um sumário que aponta para a primeira página
        let p1 = paginas(&d)[0];
        let item = d.add_object(dictionary! { "Title" => Object::string_literal("um"), "Dest" => vec![Object::Reference(p1), Object::Name(b"Fit".to_vec())] });
        let sum = d.add_object(dictionary! { "Type" => "Outlines", "First" => item, "Last" => item });
        let root = d.trailer.get(b"Root").unwrap().as_reference().unwrap();
        d.get_dictionary_mut(root).unwrap().set("Outlines", sum);
        assert_eq!(sumario(&d), [(0, "um".to_string(), Some(0))]);
        let mut x = extrair(&d, &[1]).unwrap();
        let t = tudo(&bytes(&mut x));
        assert!(!tem(&t, "SEGREDO-UM") && tem(&t, "PUBLICO-DOIS"));
        super::super::paginas::apagar(&mut d, 0).unwrap();
        let t = tudo(&bytes(&mut d));
        assert!(!tem(&t, "SEGREDO-UM") && tem(&t, "PUBLICO-DOIS"));
    }

    fn marca(especie: Especie, pontos: Vec<(f32, f32)>) -> Marca {
        Marca { pagina: 0, especie, cor: [1.0, 0.0, 0.0], pontos, vista: (200.0, 300.0), traco: 3.0, corpo: 18.0, texto: "Olá (mundo)".into(), figura: Some(std::rc::Rc::new(Figura { w: 1, h: 1, bgra: vec![0, 0, 128, 128] })) }
    }

    #[test]
    fn anotar_listar_e_apagar() {
        let mut d = pdf();
        let todas = [Especie::Tinta, Especie::MarcaTexto, Especie::Retangulo, Especie::Oval, Especie::Seta, Especie::Linha, Especie::Texto, Especie::Destaque, Especie::Sublinhado, Especie::Riscado, Especie::Nota, Especie::Figura];
        let marcas: Vec<Marca> = todas.iter().map(|&e| marca(e, vec![(10.0, 20.0), (60.0, 80.0)])).collect();
        anotar(&mut d, &marcas, "Eu", "D:20261225000000").unwrap();
        let b = bytes(&mut d);
        let mut l = Document::load_mem(&b).unwrap();
        let a = anotacoes(&l);
        assert_eq!(a.len(), todas.len());
        assert_eq!(a[2].tipo, "Square");
        assert_eq!(a[2].autor, "Eu");
        // o retângulo ficou onde foi desenhado (com a folga do traço)
        assert!((a[2].area[0] - 7.0 / 200.0).abs() < 1e-3 && (a[2].area[1] - 17.0 / 300.0).abs() < 1e-3, "{:?}", a[2].area);
        assert_eq!(a[6].texto, "Olá (mundo)");
        assert_eq!(apagar_anotacoes(&mut l, &[a[0].id, a[1].id]), 2);
        assert_eq!(anotacoes(&l).len(), todas.len() - 2);
    }

    #[test]
    fn matriz_acompanha_o_giro() {
        let caixa = [10.0, 20.0, 110.0, 220.0];
        for (giro, largura) in [(0, 100.0), (90, 200.0), (180, 100.0), (270, 200.0)] {
            let m = matriz(caixa, giro, largura);
            let altura = if giro % 180 == 0 { 200.0 } else { 100.0 };
            for (u, v) in [(0.0f32, 0.0f32), (0.25, 0.75), (1.0, 1.0)] {
                let (x, y) = aplicar(&m, u * largura, v * altura);
                let f = na_vista([x, y, x, y], caixa, giro);
                assert!((f[0] - u).abs() < 1e-4 && (f[1] - v).abs() < 1e-4, "{giro} {u} {v} -> {f:?}");
            }
        }
    }

    #[test]
    fn links() {
        let mut d = pdf();
        let p = paginas(&d);
        let interno = d.add_object(dictionary! { "Type" => "Annot", "Subtype" => "Link", "Rect" => vec![0.into(), 0.into(), 20.into(), 30.into()], "Dest" => vec![Object::Reference(p[1]), Object::Name(b"Fit".to_vec())] });
        let fora = dictionary! { "Type" => "Annot", "Subtype" => "Link", "Rect" => vec![0.into(), 0.into(), 20.into(), 30.into()], "A" => dictionary! { "S" => "URI", "URI" => Object::string_literal("https://exemplo.test/") } };
        d.get_dictionary_mut(p[0]).unwrap().set("Annots", vec![Object::Reference(interno), Object::Dictionary(fora)]);
        let l = ligacoes(&d);
        assert_eq!(l.len(), 2);
        assert_eq!(l[0].alvo, Alvo::Pagina(1));
        assert_eq!(l[1].alvo, Alvo::Endereco("https://exemplo.test/".into()));
        assert_eq!(apagar_links(&mut d), 1); // o direto (sem referência) fica
    }

    #[test]
    fn imagem_vira_pagina_e_senha() {
        let mut d = novo();
        pagina_de_imagem(&mut d, Dados::Bgra(&[0, 0, 255, 255, 0, 0, 0, 0]), 2, 1, 144.0, 72.0).unwrap();
        pagina_de_imagem(&mut d, Dados::Jpeg(&[0xFF, 0xD8, 0xFF, 0xD9], false), 2, 1, 10.0, 10.0).unwrap();
        assert_eq!(tamanho_visto(&d, 0), (144.0, 72.0));
        assert_eq!(paginas(&d).len(), 2);
        proteger(&mut d, "segredo", &[9; 32]).unwrap();
        let arq = std::env::temp_dir().join(format!("wacos-pdfx-{}.pdf", std::process::id()));
        d.save(&arq).unwrap();
        assert!(matches!(super::super::paginas::decifrar(&arq, "errada"), super::super::paginas::Cifra::Senha));
        assert!(matches!(super::super::paginas::decifrar(&arq, "segredo"), super::super::paginas::Cifra::Aberto(_)));
        let _ = std::fs::remove_file(arq);
    }

    #[test]
    fn reduzir_jpegs() {
        let mut d = novo();
        pagina_de_imagem(&mut d, Dados::Jpeg(&[7; 4000], false), 100, 100, 10.0, 10.0).unwrap();
        assert_eq!(reduzir(&mut d, |b| Some((b[..100].to_vec(), 50, 50))), 1);
    }
}
