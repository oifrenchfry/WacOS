//! O que o app lê: a busca e a lista dos mais ouvidos do diretório da Apple (sem chave), o feed RSS de cada
//! programa e o arquivo do que se segue e de onde cada episódio parou. Sem Windows aqui.

use serde_json::Value;

#[derive(Clone, Default, Debug, PartialEq)]
pub struct Programa {
    /// o número no diretório da Apple (0 = só o feed)
    pub id: u64,
    pub titulo: String,
    pub autor: String,
    pub capa: String,
    pub feed: String,
}

#[derive(Clone, Default, Debug, PartialEq)]
pub struct Episodio {
    pub titulo: String,
    /// endereço do áudio (ou vídeo)
    pub url: String,
    /// segundos desde 1970; 0 = o feed não diz
    pub data: i64,
    /// segundos; 0 = o feed não diz
    pub duracao: u32,
    pub descricao: String,
    /// a capa própria do episódio (vazia = a do programa)
    pub capa: String,
}

/// só endereços de rede entram (um feed não faz o app abrir um arquivo do PC)
fn da_rede(u: &str) -> String {
    let u = u.trim();
    let b = u.to_ascii_lowercase();
    if b.starts_with("https://") || b.starts_with("http://") {
        u.to_string()
    } else {
        String::new()
    }
}

/// a capa de 100 px do diretório em 300 px
fn capa_maior(u: &str) -> String {
    da_rede(&u.replace("/100x100bb", "/300x300bb"))
}

fn um_programa(r: &Value) -> Option<Programa> {
    let t = |k: &str| r[k].as_str().unwrap_or_default().trim().to_string();
    let titulo = [t("collectionName"), t("trackName"), t("name")].into_iter().find(|s| !s.is_empty())?;
    let id = r["collectionId"].as_u64().or_else(|| r["id"].as_str().and_then(|s| s.parse().ok())).unwrap_or(0);
    let capa = [t("artworkUrl600"), capa_maior(&t("artworkUrl100"))].into_iter().find(|s| !s.is_empty()).unwrap_or_default();
    Some(Programa { id, titulo, autor: t("artistName"), capa: da_rede(&capa), feed: da_rede(&t("feedUrl")) })
}

/// itunes.apple.com/search e /lookup: {"results":[...]}
pub fn busca(json: &str) -> Vec<Programa> {
    let v: Value = serde_json::from_str(json).unwrap_or(Value::Null);
    v["results"].as_array().into_iter().flatten().filter_map(um_programa).filter(|p| !p.feed.is_empty()).collect()
}

/// rss.marketingtools.apple.com .../podcasts/top: {"feed":{"results":[{id,name,artistName,artworkUrl100}]}}
/// (sem o endereço do feed: ele vem do lookup quando o programa é aberto)
pub fn paradas(json: &str) -> Vec<Programa> {
    let v: Value = serde_json::from_str(json).unwrap_or(Value::Null);
    v["feed"]["results"].as_array().into_iter().flatten().filter_map(um_programa).filter(|p| p.id != 0).collect()
}

// ---------------------------------------------------------------- o feed RSS

const ITUNES: &str = "http://www.itunes.com/dtds/podcast-1.0.dtd";

fn filho<'a, 'i>(n: roxmltree::Node<'a, 'i>, nome: &str) -> Option<roxmltree::Node<'a, 'i>> {
    n.children().find(|c| c.is_element() && c.tag_name().name() == nome && c.tag_name().namespace().is_none())
}
fn itunes<'a, 'i>(n: roxmltree::Node<'a, 'i>, nome: &str) -> Option<roxmltree::Node<'a, 'i>> {
    n.children().find(|c| c.is_element() && c.tag_name().name() == nome && c.tag_name().namespace() == Some(ITUNES))
}
fn texto(n: Option<roxmltree::Node>) -> String {
    n.map(|n| n.children().filter_map(|c| c.text()).collect::<String>().trim().to_string()).unwrap_or_default()
}

/// o programa e os episódios (os que têm áudio, na ordem do feed, no máximo `max`)
pub fn feed(xml: &str, max: usize) -> Option<(Programa, String, Vec<Episodio>)> {
    let opcoes = roxmltree::ParsingOptions { allow_dtd: false, ..Default::default() };
    let doc = roxmltree::Document::parse_with_options(xml.trim_start_matches('\u{feff}').trim_start(), opcoes).ok()?;
    let canal = filho(doc.root_element(), "channel")?;
    let href = |n: Option<roxmltree::Node>| n.and_then(|n| n.attribute("href")).map(da_rede).unwrap_or_default();
    let capa = [href(itunes(canal, "image")), da_rede(&texto(filho(canal, "image").and_then(|i| filho(i, "url"))))].into_iter().find(|s| !s.is_empty()).unwrap_or_default();
    let programa = Programa { id: 0, titulo: sem_html(&texto(filho(canal, "title"))), autor: sem_html(&texto(itunes(canal, "author"))), capa, feed: String::new() };
    let descricao = sem_html(&texto(filho(canal, "description").or_else(|| itunes(canal, "summary"))));
    let mut episodios = Vec::new();
    for item in canal.children().filter(|c| c.is_element() && c.tag_name().name() == "item") {
        let Some(url) = filho(item, "enclosure").and_then(|e| e.attribute("url")).map(da_rede).filter(|u| !u.is_empty()) else { continue };
        episodios.push(Episodio {
            titulo: sem_html(&texto(filho(item, "title"))),
            url,
            data: data_rfc822(&texto(filho(item, "pubDate"))).unwrap_or(0),
            duracao: duracao(&texto(itunes(item, "duration"))),
            descricao: sem_html(&texto(filho(item, "description").or_else(|| itunes(item, "summary")))),
            capa: href(itunes(item, "image")),
        });
        if episodios.len() >= max {
            break;
        }
    }
    Some((programa, descricao, episodios))
}

/// "3600", "59:10", "1:02:03" -> segundos
pub fn duracao(s: &str) -> u32 {
    let mut total = 0u64;
    for p in s.trim().split(':') {
        let Ok(v) = p.parse::<f64>() else { return 0 };
        if !(0.0..1e7).contains(&v) {
            return 0;
        }
        total = total.saturating_mul(60).saturating_add(v as u64);
    }
    u32::try_from(total).unwrap_or(0)
}

/// dias desde 1970 de uma data do calendário
fn dias(ano: i64, mes: i64, dia: i64) -> i64 {
    let a = if mes <= 2 { ano - 1 } else { ano };
    let era = a.div_euclid(400);
    let ya = a - era * 400;
    let mp = (mes + 9) % 12;
    let da = (153 * mp + 2) / 5 + dia - 1;
    era * 146097 + ya * 365 + ya / 4 - ya / 100 + da - 719468
}

/// "Tue, 22 Dec 2026 08:00:00 -0300" -> segundos desde 1970
pub fn data_rfc822(s: &str) -> Option<i64> {
    let s = s.split_once(',').map(|(_, r)| r).unwrap_or(s);
    let mut p = s.split_whitespace();
    let dia: i64 = p.next()?.parse().ok()?;
    let nome = p.next()?.to_ascii_lowercase();
    let mes = ["jan", "feb", "mar", "apr", "may", "jun", "jul", "aug", "sep", "oct", "nov", "dec"].iter().position(|m| nome.starts_with(m))? as i64 + 1;
    let mut ano: i64 = p.next()?.parse().ok()?;
    if ano < 100 {
        ano += 2000;
    }
    if !(1..=31).contains(&dia) || !(1970..=9999).contains(&ano) {
        return None;
    }
    let mut h = p.next().unwrap_or("0:0").split(':').map(|x| x.parse::<i64>().unwrap_or(0));
    let (hora, min, seg) = (h.next().unwrap_or(0), h.next().unwrap_or(0), h.next().unwrap_or(0));
    let fuso = p.next().unwrap_or("GMT");
    let desvio = match fuso {
        z if (z.starts_with('+') || z.starts_with('-')) && z.len() == 5 => {
            let v: i64 = z[1..].parse().unwrap_or(0);
            let m = (v / 100) * 60 + v % 100;
            if z.starts_with('-') {
                -m
            } else {
                m
            }
        }
        "EST" => -300,
        "EDT" | "AST" => -240,
        "CST" => -360,
        "CDT" => -300,
        "PST" => -480,
        "PDT" => -420,
        _ => 0,
    };
    Some(dias(ano, mes, dia) * 86400 + hora * 3600 + min * 60 + seg - desvio * 60)
}

/// texto corrido de uma descrição em HTML: sem marcas, entidades comuns trocadas, linhas em branco juntas
pub fn sem_html(s: &str) -> String {
    let mut o = String::new();
    let mut resto = s;
    while let Some(c) = resto.chars().next() {
        if c == '<' {
            if let Some(f) = resto.find('>') {
                let marca = resto[1..f].trim_start_matches('/').to_ascii_lowercase();
                let nome = marca.split(|c: char| !c.is_ascii_alphanumeric()).next().unwrap_or("");
                if matches!(nome, "br" | "p" | "li" | "div" | "h1" | "h2" | "h3" | "ul" | "ol") {
                    o.push('\n');
                }
                resto = &resto[f + 1..];
                continue;
            }
        } else if c == '&' {
            if let Some(f) = resto.find(';').filter(|&f| f <= 10) {
                let e = &resto[1..f];
                let letra = match e {
                    "amp" => Some('&'),
                    "lt" => Some('<'),
                    "gt" => Some('>'),
                    "quot" => Some('"'),
                    "apos" => Some('\''),
                    "nbsp" => Some(' '),
                    "hellip" => Some('…'),
                    "mdash" => Some('—'),
                    "ndash" => Some('–'),
                    "rsquo" => Some('’'),
                    "lsquo" => Some('‘'),
                    "rdquo" => Some('”'),
                    "ldquo" => Some('“'),
                    _ => e.strip_prefix('#').and_then(|n| match n.strip_prefix(['x', 'X']) {
                        Some(h) => u32::from_str_radix(h, 16).ok(),
                        None => n.parse().ok(),
                    })
                    .and_then(char::from_u32),
                };
                if let Some(l) = letra {
                    o.push(l);
                    resto = &resto[f + 1..];
                    continue;
                }
            }
        }
        o.push(c);
        resto = &resto[c.len_utf8()..];
    }
    let mut saida = String::new();
    for linha in o.lines().map(|l| l.split_whitespace().collect::<Vec<_>>().join(" ")).filter(|l| !l.is_empty()) {
        if !saida.is_empty() {
            saida.push('\n');
        }
        saida.push_str(&linha);
    }
    saida
}

/// "1 h 5 min", "42 min"
pub fn tempo_curto(seg: u32) -> String {
    let m = (seg + 30) / 60;
    if m >= 60 {
        format!("{} h {} min", m / 60, m % 60)
    } else {
        format!("{} min", m.max(1))
    }
}

/// "1:02:03", "4:05"
pub fn relogio(seg: f64) -> String {
    let t = if seg.is_finite() { seg.max(0.0) as u64 } else { 0 };
    if t >= 3600 {
        format!("{}:{:02}:{:02}", t / 3600, t / 60 % 60, t % 60)
    } else {
        format!("{}:{:02}", t / 60, t % 60)
    }
}
