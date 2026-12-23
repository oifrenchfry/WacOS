//! As respostas do Wiktionary, do Datamuse (sinônimos) e da Wikipedia viram blocos de texto. Sem Windows aqui: só o
//! parse.

use serde_json::Value;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Estilo {
    /// a palavra
    Titulo,
    /// a língua da entrada
    Secao,
    /// substantivo, verbo...
    Classe,
    Definicao,
    Exemplo,
    /// parágrafo da Wikipedia
    Corpo,
}

pub type Bloco = (Estilo, String);

/// tira as marcas HTML e resolve as entidades; o conteúdo de <style>/<script> some
pub fn sem_html(h: &str) -> String {
    let mut o = String::with_capacity(h.len());
    let mut resto = h;
    let mut pular: Option<&str> = None;
    while let Some(i) = resto.find('<') {
        if pular.is_none() {
            o.push_str(&resto[..i]);
        }
        let Some(f) = resto[i..].find('>') else {
            resto = "";
            break;
        };
        let tag = resto[i + 1..i + f].to_ascii_lowercase();
        resto = &resto[i + f + 1..];
        match pular {
            Some(p) => {
                if tag.strip_prefix('/').is_some_and(|t| t.trim() == p) {
                    pular = None;
                }
            }
            None => {
                let nome = tag.split(|c: char| c.is_whitespace() || c == '/').next().unwrap_or("");
                if (nome == "style" || nome == "script") && !tag.ends_with('/') {
                    pular = Some(if nome == "style" { "style" } else { "script" });
                } else if nome == "li" || nome == "br" || tag.starts_with("/li") || tag.starts_with("/p") {
                    o.push(' ');
                }
            }
        }
    }
    if pular.is_none() {
        o.push_str(resto);
    }
    entidades(&o).split_whitespace().collect::<Vec<_>>().join(" ")
}

fn entidades(s: &str) -> String {
    let mut o = String::with_capacity(s.len());
    let mut resto = s;
    while let Some(i) = resto.find('&') {
        o.push_str(&resto[..i]);
        resto = &resto[i..];
        let fim = resto.char_indices().take(12).find(|(_, c)| *c == ';').map(|(i, _)| i);
        let c = fim.and_then(|f| match &resto[1..f] {
            "amp" => Some('&'),
            "lt" => Some('<'),
            "gt" => Some('>'),
            "quot" => Some('"'),
            "apos" => Some('\''),
            "nbsp" => Some(' '),
            "ndash" => Some('–'),
            "mdash" => Some('—'),
            "hellip" => Some('…'),
            n => {
                let n = n.strip_prefix('#')?;
                let v = match n.strip_prefix(['x', 'X']) {
                    Some(h) => u32::from_str_radix(h, 16).ok()?,
                    None => n.parse().ok()?,
                };
                char::from_u32(v)
            }
        });
        match (c, fim) {
            (Some(c), Some(f)) => {
                o.push(c);
                resto = &resto[f + 1..];
            }
            _ => {
                o.push('&');
                resto = &resto[1..];
            }
        }
    }
    o.push_str(resto);
    o
}

/// /api/rest_v1/page/definition/<palavra>: { "en": [ {partOfSpeech, language, definitions:[{definition, examples}]} ] }.
/// `preferida`: o código da língua do WacOS; vem primeiro, depois o inglês, depois as outras (no máximo 4).
pub fn definicoes(json: &str, palavra: &str, preferida: &str) -> Option<Vec<Bloco>> {
    let v: Value = serde_json::from_str(json).ok()?;
    let obj = v.as_object()?;
    let mut linguas: Vec<&String> = obj.iter().filter(|(_, e)| e.is_array()).map(|(k, _)| k).collect();
    linguas.sort_by_key(|k| if k.as_str() == preferida { 0 } else if k.as_str() == "en" { 1 } else { 2 });
    let mut out = vec![(Estilo::Titulo, palavra.to_string())];
    let mut tem = false;
    for k in linguas.into_iter().take(4) {
        let mut cabecalho = false;
        for entrada in obj[k].as_array()? {
            let mut itens = Vec::new();
            let mut n = 0;
            for d in entrada["definitions"].as_array().into_iter().flatten() {
                let t = sem_html(d["definition"].as_str().unwrap_or_default());
                if t.is_empty() {
                    continue;
                }
                n += 1;
                itens.push((Estilo::Definicao, format!("{n}  {t}")));
                // o campo também traz listas de palavras relacionadas e rótulos soltos ("apple:"): não são frases
                let exemplos = d["examples"].as_array().into_iter().flatten().filter_map(Value::as_str).filter(|h| !h.contains("<li"));
                for e in exemplos.map(sem_html).filter(|e| !e.is_empty() && !e.ends_with(':')).take(2) {
                    itens.push((Estilo::Exemplo, e));
                }
                if n >= 12 {
                    break;
                }
            }
            if itens.is_empty() {
                continue;
            }
            if !cabecalho {
                out.push((Estilo::Secao, entrada["language"].as_str().unwrap_or(k).to_string()));
                cabecalho = true;
            }
            out.push((Estilo::Classe, entrada["partOfSpeech"].as_str().unwrap_or_default().to_string()));
            out.extend(itens);
            tem = true;
        }
    }
    tem.then_some(out)
}

/// opensearch do MediaWiki: ["pedido", ["sugestão", ...], ...]
pub fn sugestoes(json: &str) -> Vec<String> {
    let v: Value = serde_json::from_str(json).unwrap_or(Value::Null);
    v[1].as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(str::to_string)).collect()).unwrap_or_default()
}

/// /api/rest_v1/page/summary/<título> da Wikipedia
pub fn resumo(json: &str) -> Option<Vec<Bloco>> {
    let v: Value = serde_json::from_str(json).ok()?;
    let texto = v["extract"].as_str().filter(|t| !t.trim().is_empty())?;
    let mut out = vec![(Estilo::Titulo, v["title"].as_str().unwrap_or_default().to_string())];
    if let Some(d) = v["description"].as_str().filter(|d| !d.is_empty()) {
        out.push((Estilo::Classe, d.to_string()));
    }
    out.extend(texto.split('\n').map(str::trim).filter(|p| !p.is_empty()).map(|p| (Estilo::Corpo, p.to_string())));
    Some(out)
}

/// as respostas do Datamuse (rel_syn e rel_ant): só existe para palavras em inglês
pub fn sinonimos(syn: &str, ant: &str, palavra: &str, rotulo_syn: &str, rotulo_ant: &str) -> Option<Vec<Bloco>> {
    let lista = |j: &str| -> Vec<String> {
        let v: Value = serde_json::from_str(j).unwrap_or(Value::Null);
        v.as_array().into_iter().flatten().filter_map(|x| x["word"].as_str().map(str::to_string)).collect()
    };
    let mut b = vec![(Estilo::Titulo, palavra.to_string())];
    for (rotulo, v) in [(rotulo_syn, lista(syn)), (rotulo_ant, lista(ant))] {
        if !v.is_empty() {
            b.push((Estilo::Secao, rotulo.to_string()));
            b.push((Estilo::Corpo, v.join(", ")));
        }
    }
    (b.len() > 1).then_some(b)
}

/// a palavra (com hífen e apóstrofo) que passa pela posição `pos` de um texto em UTF-16
pub fn palavra_em(t: &[u16], pos: usize) -> Option<String> {
    let cs: Vec<(usize, char)> = char::decode_utf16(t.iter().copied())
        .map(|c| c.unwrap_or(' '))
        .scan(0, |i, c| {
            let aqui = *i;
            *i += c.len_utf16();
            Some((aqui, c))
        })
        .collect();
    let k = cs.iter().rposition(|&(i, _)| i <= pos)?;
    let de_palavra = |c: char| c.is_alphabetic() || "-'’".contains(c);
    if !de_palavra(cs[k].1) {
        return None;
    }
    let de = cs[..k].iter().rposition(|&(_, c)| !de_palavra(c)).map_or(0, |i| i + 1);
    let ate = cs[k..].iter().position(|&(_, c)| !de_palavra(c)).map_or(cs.len(), |i| i + k);
    let p: String = cs[de..ate].iter().map(|&(_, c)| c).collect();
    let p = p.trim_matches(|c: char| !c.is_alphabetic()).to_string();
    (!p.is_empty()).then_some(p)
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn sinonimos_e_palavra_clicada() {
        let b = sinonimos(r#"[{"word":"glad"},{"word":"felicitous"}]"#, "[]", "happy", "S", "A").unwrap();
        assert_eq!(b[2], (Estilo::Corpo, "glad, felicitous".to_string()));
        assert!(sinonimos("[]", "oops", "x", "S", "A").is_none());
        let t: Vec<u16> = "😀 a well-known fact.".encode_utf16().collect();
        assert_eq!(palavra_em(&t, 7).as_deref(), Some("well-known"));
        assert_eq!(palavra_em(&t, 19).as_deref(), Some("fact"));
        assert_eq!(palavra_em(&t, 4), None);
        assert_eq!(palavra_em(&t, 0), None);
    }

    #[test]
    fn html_vira_texto() {
        assert_eq!(sem_html(r##"A <a href="#x">round</a> fruit&#44; &amp; more<style>.a{}</style>."##), "A round fruit, & more.");
        assert_eq!(sem_html("um &nbsp; dois &xyz; &"), "um dois &xyz; &");
        assert_eq!(sem_html("a < b"), "a");
    }

    #[test]
    fn definicoes_na_ordem_da_lingua() {
        let j = r#"{"fr":[{"partOfSpeech":"Noun","language":"French","definitions":[{"definition":"x"}]}],
                    "en":[{"partOfSpeech":"Noun","language":"English","definitions":[{"definition":"<b>A</b> fruit","examples":["<ul><li>rose apple</li></ul>","apple:","An <i>apple</i>"]},{"definition":""}]}]}"#;
        let b = definicoes(j, "apple", "pt").unwrap();
        assert_eq!(b[0], (Estilo::Titulo, "apple".into()));
        assert_eq!(b[1], (Estilo::Secao, "English".into()));
        assert_eq!(b[3], (Estilo::Definicao, "1  A fruit".into()));
        assert_eq!(b[4], (Estilo::Exemplo, "An apple".into()));
        assert!(definicoes(r#"{"title":"Not found."}"#, "zz", "en").is_none());
    }

    #[test]
    fn sugestoes_e_resumo() {
        assert_eq!(sugestoes(r#"["ap",["apple","apt"],[],[]]"#), ["apple", "apt"]);
        assert!(resumo(r#"{"title":"Not found."}"#).is_none());
        assert_eq!(resumo(r#"{"title":"Apple","description":"fruit","extract":"A.\nB."}"#).unwrap().len(), 4);
    }
}
