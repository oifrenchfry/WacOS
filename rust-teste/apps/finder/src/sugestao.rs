//! "Sugerir nomes de arquivo" (macOS 27): só regras simples, sem rede nem IA. O nome sai do que está dentro do arquivo
//! (título ou primeira linha) e do jeito que os outros arquivos da pasta são nomeados. Este arquivo não usa o Windows:
//! dá para testar em qualquer sistema.

pub const MAXIMO: usize = 3;
const TAMANHO: usize = 60;

/// o que se sabe do arquivo que está sendo renomeado
pub struct Pedido<'a> {
    /// o nome atual, sem a extensão
    pub atual: &'a str,
    /// os outros arquivos da pasta, sem a extensão
    pub vizinhos: &'a [String],
    /// o título achado dentro do arquivo
    pub titulo: Option<&'a str>,
    /// ano, mês, dia, hora e minuto da última modificação
    pub data: (i32, u32, u32, u32, u32),
    /// "Foto" ou "Vídeo" (já traduzido), para os arquivos de câmera sem título
    pub midia: Option<&'a str>,
}

/// um texto qualquer como nome de arquivo: sem os caracteres proibidos, numa linha e não muito longo
pub fn limpar(s: &str) -> Option<String> {
    let s = s.trim();
    let s = s.strip_prefix("Microsoft Word - ").unwrap_or(s);
    let mut t = String::new();
    for c in s.chars() {
        let c = match c {
            ':' => {
                t.push_str(" -");
                ' '
            }
            '/' | '\\' | '|' => '-',
            '*' | '?' | '"' | '<' | '>' => ' ',
            c if c.is_control() || c.is_whitespace() => ' ',
            c => c,
        };
        if c == ' ' && (t.ends_with(' ') || t.is_empty()) {
            continue;
        }
        t.push(c);
    }
    if t.chars().count() > TAMANHO {
        let corte: String = t.chars().take(TAMANHO + 1).collect();
        t = match corte.rfind(' ') {
            Some(i) if i > TAMANHO / 3 => corte[..i].to_string(),
            _ => corte.chars().take(TAMANHO).collect(),
        };
    }
    let t = t.trim_matches(|c: char| c == ' ' || c == '.' || c == '-' || c == ',' || c == ';').to_string();
    (t.chars().filter(|c| c.is_alphabetic()).count() >= 3 && !generico(&t)).then_some(t)
}

/// nomes que não dizem nada ("IMG_1234", "Documento (2)", "download")
pub fn generico(nome: &str) -> bool {
    let n = nome.trim().to_lowercase();
    if n.is_empty() {
        return true;
    }
    const INICIOS: [&str; 24] = [
        "img", "dsc", "dscn", "pxl", "vid", "mvimg", "image", "imagem", "photo", "foto", "video", "vídeo", "scan", "document", "documento", "doc", "untitled", "new text document", "novo documento de texto", "novo arquivo", "sem título", "download", "arquivo", "file",
    ];
    if INICIOS.iter().any(|p| n.strip_prefix(p).is_some_and(|r| !r.starts_with(|c: char| c.is_alphabetic()) && r.chars().filter(|c| c.is_alphabetic()).count() <= 2)) {
        return true;
    }
    // só números e letras de hexadecimal: códigos, datas coladas, UUIDs
    n.chars().filter(|c| c.is_ascii_digit()).count() >= 4 && n.chars().all(|c| c.is_ascii_hexdigit() || "-_ ().".contains(c))
}

/// a primeira linha que serve de título num texto (".md" prefere o primeiro "#")
pub fn primeira_linha(texto: &str, ext: &str) -> Option<String> {
    if ext == ".rtf" {
        return primeira_linha(&sem_rtf(texto), ".txt");
    }
    let linhas: Vec<&str> = texto.trim_start_matches('\u{FEFF}').lines().take(200).map(str::trim).collect();
    let mut inicio = 0;
    if linhas.first() == Some(&"---") {
        // o cabeçalho do Markdown: o "title:" vale mais que o texto
        let fim = linhas.iter().skip(1).position(|l| *l == "---").map(|i| i + 1).unwrap_or(0);
        for l in &linhas[..fim] {
            if let Some(t) = l.strip_prefix("title:") {
                return limpar(t.trim().trim_matches(['"', '\'']));
            }
        }
        inicio = fim + 1;
    }
    let linhas = linhas.get(inicio..).unwrap_or(&[]);
    if ext == ".md" || ext == ".markdown" {
        if let Some(t) = linhas.iter().find_map(|l| l.strip_prefix("# ")) {
            return limpar(&t.replace(['*', '`'], ""));
        }
    }
    linhas
        .iter()
        .map(|l| l.trim_start_matches(['#', '>', '-', '*', '+', '=', ' ']).replace(['*', '`'], ""))
        .find(|l| !l.is_empty() && !l.starts_with("<!") && !l.starts_with("#!") && !l.starts_with("http"))
        .and_then(|l| limpar(&l))
}

/// o texto de um RTF, sem as tabelas de fontes e cores
fn sem_rtf(s: &str) -> String {
    let mut out = String::new();
    let mut it = s.chars().peekable();
    let (mut nivel, mut pular) = (0i32, 0i32);
    while let Some(c) = it.next() {
        match c {
            '{' => nivel += 1,
            '}' => {
                if nivel == pular {
                    pular = 0;
                }
                nivel -= 1;
            }
            '\\' => match it.peek().copied() {
                Some('*') => {
                    it.next();
                    if pular == 0 {
                        pular = nivel;
                    }
                }
                Some('\'') => {
                    it.next();
                    let h: String = [it.next(), it.next()].into_iter().flatten().collect();
                    if let (0, Ok(b)) = (pular, u8::from_str_radix(&h, 16)) {
                        out.push(b as char);
                    }
                }
                Some(x) if x.is_ascii_alphabetic() => {
                    let mut palavra = String::new();
                    while it.peek().is_some_and(|c| c.is_ascii_alphabetic()) {
                        palavra.extend(it.next());
                    }
                    let mut num = String::new();
                    while it.peek().is_some_and(|c| c.is_ascii_digit() || *c == '-') {
                        num.extend(it.next());
                    }
                    if it.peek() == Some(&' ') {
                        it.next();
                    }
                    match palavra.as_str() {
                        "par" | "line" if pular == 0 => out.push('\n'),
                        "fonttbl" | "colortbl" | "stylesheet" | "info" | "pict" if pular == 0 => pular = nivel,
                        "u" if pular == 0 => {
                            if let Ok(n) = num.parse::<i32>() {
                                out.extend(char::from_u32(n as u16 as u32));
                                it.next(); // a letra de reserva
                            }
                        }
                        _ => {}
                    }
                }
                _ => {
                    if let Some(x) = it.next() {
                        if pular == 0 {
                            out.push(x);
                        }
                    }
                }
            },
            '\r' | '\n' => {}
            c => {
                if pular == 0 {
                    out.push(c);
                }
            }
        }
    }
    out
}

fn entidades(s: &str) -> String {
    let mut out = String::new();
    let mut resto = s;
    while let Some(i) = resto.find('&') {
        out.push_str(&resto[..i]);
        resto = &resto[i..];
        let fim = resto.find(';').filter(|&f| f <= 10);
        let c = fim.and_then(|f| match &resto[1..f] {
            "amp" => Some('&'),
            "lt" => Some('<'),
            "gt" => Some('>'),
            "quot" => Some('"'),
            "apos" => Some('\''),
            n => n.strip_prefix("#x").and_then(|h| u32::from_str_radix(h, 16).ok()).or_else(|| n.strip_prefix('#').and_then(|d| d.parse().ok())).and_then(char::from_u32),
        });
        match (c, fim) {
            (Some(c), Some(f)) => {
                out.push(c);
                resto = &resto[f + 1..];
            }
            _ => {
                out.push('&');
                resto = &resto[1..];
            }
        }
    }
    out.push_str(resto);
    out
}

/// o que vem depois de "<tag" (a marca inteira, não "<tagOutra"), com o que sobra dos atributos
fn depois_da_marca<'a>(xml: &'a str, tag: &str) -> Option<&'a str> {
    let abre = format!("<{tag}");
    let mut resto = xml;
    loop {
        let i = resto.find(&abre)?;
        resto = &resto[i + abre.len()..];
        if resto.starts_with(['>', ' ', '/', '\t', '\r', '\n']) {
            return Some(resto);
        }
    }
}
/// o texto de `<tag …>…</tag>`, sem as marcas de dentro
pub fn xml_marca(xml: &str, tag: &str) -> Option<String> {
    let r = depois_da_marca(xml, tag)?;
    let f = r.find('>')?;
    if r[..f].ends_with('/') {
        return None;
    }
    let r = &r[f + 1..];
    let dentro = &r[..r.find(&format!("</{tag}>"))?];
    let mut texto = String::new();
    let mut marca = false;
    for c in dentro.chars() {
        match c {
            '<' => marca = true,
            '>' => marca = false,
            c if !marca => texto.push(c),
            _ => {}
        }
    }
    Some(entidades(&texto))
}

/// o primeiro parágrafo com texto de um `word/document.xml`
pub fn primeiro_paragrafo_docx(xml: &str) -> Option<String> {
    for p in xml.split("</w:p>").take(60) {
        let mut linha = String::new();
        let mut resto = p;
        while let Some(r) = depois_da_marca(resto, "w:t") {
            let Some(f) = r.find('>') else { break };
            if !r[..f].ends_with('/') {
                let t = &r[f + 1..];
                linha.push_str(&t[..t.find('<').unwrap_or(t.len())]);
            }
            resto = &r[f + 1..];
        }
        if let Some(t) = limpar(&entidades(&linha)) {
            return Some(t);
        }
    }
    None
}

/// o /Title de um PDF, ou o dc:title do XMP (os PDFs que guardam isso comprimido ficam sem sugestão)
pub fn titulo_pdf(b: &[u8]) -> Option<String> {
    let acha = |de: usize, o: &[u8]| b.get(de..).and_then(|r| r.windows(o.len()).position(|w| w == o)).map(|i| i + de);
    let mut de = 0;
    while let Some(i) = acha(de, b"/Title") {
        de = i + 6;
        let mut j = de;
        while b.get(j).is_some_and(|c| c.is_ascii_whitespace()) {
            j += 1;
        }
        let bytes = match b.get(j) {
            Some(b'(') => texto_pdf(&b[j + 1..]),
            Some(b'<') if b.get(j + 1) != Some(&b'<') => {
                let hex: Vec<u8> = b[j + 1..].iter().take(2048).take_while(|&&c| c != b'>').copied().filter(u8::is_ascii_hexdigit).collect();
                hex.chunks_exact(2).filter_map(|p| u8::from_str_radix(std::str::from_utf8(p).ok()?, 16).ok()).collect()
            }
            _ => continue,
        };
        let t = if bytes.starts_with(&[0xFE, 0xFF]) {
            let u: Vec<u16> = bytes[2..].chunks_exact(2).map(|c| u16::from_be_bytes([c[0], c[1]])).collect();
            String::from_utf16_lossy(&u)
        } else {
            match std::str::from_utf8(&bytes) {
                Ok(s) => s.to_string(),
                Err(_) => bytes.iter().map(|&c| c as char).collect(),
            }
        };
        if let Some(t) = limpar(&t) {
            return Some(t);
        }
    }
    let i = acha(0, b"<dc:title")?;
    let fim = acha(i, b"</dc:title>")?;
    let xml = String::from_utf8_lossy(&b[i..fim + 11]);
    limpar(&xml_marca(&xml, "rdf:li").unwrap_or_default())
}
/// o texto entre parênteses de um PDF (com as barras de escape)
fn texto_pdf(b: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut nivel = 0;
    let mut i = 0;
    while i < b.len() && out.len() < 1024 {
        match b[i] {
            b'\\' => {
                i += 1;
                match b.get(i) {
                    Some(b'n' | b'r' | b't') => out.push(b' '),
                    Some(&c) if (b'0'..=b'7').contains(&c) => {
                        let mut v = 0u32;
                        let mut n = 0;
                        while n < 3 && b.get(i).is_some_and(|c| (b'0'..=b'7').contains(c)) {
                            v = v * 8 + (b[i] - b'0') as u32;
                            i += 1;
                            n += 1;
                        }
                        out.push(v as u8);
                        continue;
                    }
                    Some(&c) => out.push(c),
                    None => {}
                }
            }
            b'(' => {
                nivel += 1;
                out.push(b'(');
            }
            b')' if nivel == 0 => break,
            b')' => {
                nivel -= 1;
                out.push(b')');
            }
            c => out.push(c),
        }
        i += 1;
    }
    out
}

fn data_iso(s: &str) -> bool {
    let b = s.as_bytes();
    b.len() >= 10 && (0..10).all(|i| if i == 4 || i == 7 { b[i] == b'-' } else { b[i].is_ascii_digit() })
}

/// o nome que continua uma numeração da pasta ("Relatório 3" depois de "Relatório 1" e "Relatório 2")
fn proximo_da_serie(vizinhos: &[String]) -> Option<String> {
    // começo (com o separador) → quantos, o maior número, a largura dele
    let mut series: Vec<(&str, usize, u64, usize)> = Vec::new();
    for v in vizinhos {
        let comeco = v.trim_end_matches(|c: char| c.is_ascii_digit());
        let numero = &v[comeco.len()..];
        if numero.is_empty() || numero.len() > 4 || !comeco.ends_with([' ', '-', '_']) || data_iso(v) {
            continue;
        }
        let base = comeco.trim_end_matches([' ', '-', '_']);
        if generico(base) || !base.chars().any(char::is_alphabetic) {
            continue;
        }
        let n: u64 = numero.parse().unwrap_or(0);
        match series.iter_mut().find(|s| s.0 == comeco) {
            Some(s) => {
                s.1 += 1;
                if n >= s.2 {
                    s.2 = n;
                    s.3 = numero.len();
                }
            }
            None => series.push((comeco, 1, n, numero.len())),
        }
    }
    let s = series.into_iter().filter(|s| s.1 >= 2).max_by_key(|s| s.1)?;
    Some(format!("{}{:0largura$}", s.0, s.2 + 1, largura = s.3))
}

/// o "Assunto - " com que boa parte da pasta começa
fn assunto_da_pasta(vizinhos: &[String]) -> Option<&str> {
    let mut grupos: Vec<(&str, usize)> = Vec::new();
    for v in vizinhos {
        let Some(i) = v.find(" - ") else { continue };
        let a = &v[..i + 3];
        if data_iso(v) || generico(&v[..i]) {
            continue;
        }
        match grupos.iter_mut().find(|g| g.0 == a) {
            Some(g) => g.1 += 1,
            None => grupos.push((a, 1)),
        }
    }
    grupos.into_iter().filter(|g| g.1 >= 2 && g.1 * 2 >= vizinhos.len()).max_by_key(|g| g.1).map(|g| g.0)
}

/// até três nomes (sem a extensão), o melhor primeiro
pub fn montar(p: &Pedido) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let (a, m, d, hora, min) = p.data;
    let dia = format!("{a:04}-{m:02}-{d:02}");
    let com_data = p.vizinhos.iter().filter(|v| data_iso(v)).count();
    if let Some(t) = p.titulo {
        if com_data >= 2 && com_data * 2 >= p.vizinhos.len() {
            out.push(format!("{dia} {t}"));
        }
        if let Some(assunto) = assunto_da_pasta(p.vizinhos) {
            if !t.starts_with(assunto) {
                out.push(format!("{assunto}{t}"));
            }
        }
        out.push(t.to_string());
    }
    if generico(p.atual) {
        out.extend(proximo_da_serie(p.vizinhos));
        if let (Some(midia), None) = (p.midia, p.titulo) {
            out.push(format!("{midia} {dia} {hora:02}.{min:02}"));
        }
    }
    let mut vistos: Vec<String> = vec![p.atual.to_lowercase()];
    vistos.extend(p.vizinhos.iter().map(|v| v.to_lowercase()));
    out.retain(|s| {
        let k = s.to_lowercase();
        let novo = !vistos.contains(&k);
        vistos.push(k);
        novo
    });
    out.truncate(MAXIMO);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v(l: &[&str]) -> Vec<String> {
        l.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn titulos_de_dentro_do_arquivo() {
        assert_eq!(primeira_linha("intro\n\n# Plano de **Viagem**: Japão\n", ".md").as_deref(), Some("Plano de Viagem - Japão"));
        assert_eq!(primeira_linha("---\ntitle: \"Ata da reunião\"\n---\ntexto", ".md").as_deref(), Some("Ata da reunião"));
        assert_eq!(primeira_linha("\n\n  Lista de compras \nleite", ".txt").as_deref(), Some("Lista de compras"));
        assert_eq!(primeira_linha(r"{\rtf1{\fonttbl{\f0 Arial;}}\f0 Carta ao s\'edndico\par texto}", ".rtf").as_deref(), Some("Carta ao síndico"));
        let docx = r#"<w:body><w:p><w:pPr/></w:p><w:p><w:r><w:t>Orça</w:t></w:r><w:r><w:t xml:space="preserve">mento &amp; prazos</w:t></w:r></w:p></w:body>"#;
        assert_eq!(primeiro_paragrafo_docx(docx).as_deref(), Some("Orçamento & prazos"));
        assert_eq!(xml_marca("<cp:coreProperties><dc:title>Proposta</dc:title></cp:coreProperties>", "dc:title").as_deref(), Some("Proposta"));
        assert_eq!(xml_marca("<dc:title/>", "dc:title"), None);
        assert_eq!(titulo_pdf(b"<< /Title (Contrato \\(vers\\343o 2\\)) >>").as_deref(), Some("Contrato (versão 2)"));
        assert_eq!(titulo_pdf(b"<< /Title <FEFF004F006C00E1002000410062006F> >>").as_deref(), Some("Olá Abo"));
        assert_eq!(titulo_pdf(b"<< /Title () >> <dc:title><rdf:Alt><rdf:li xml:lang=\"x\">Manual</rdf:li></rdf:Alt></dc:title>").as_deref(), Some("Manual"));
    }

    #[test]
    fn nomes_genericos() {
        for n in ["IMG_1234", "Documento (2)", "download", "DSC00042", "a1b2c3d4-e5f6-7890", "Untitled 3", "New Text Document"] {
            assert!(generico(n), "{n}");
        }
        for n in ["Imposto de renda", "Documentation", "Photography notes", "Relatório 2"] {
            assert!(!generico(n), "{n}");
        }
        assert_eq!(limpar("a/b"), None);
        assert!(limpar(&"palavra ".repeat(30)).unwrap().chars().count() <= 60);
    }

    #[test]
    fn segue_o_jeito_da_pasta() {
        let base = Pedido { atual: "Documento", vizinhos: &[], titulo: Some("Aluguel"), data: (2026, 12, 3, 9, 5), midia: None };
        assert_eq!(montar(&base), v(&["Aluguel"]));
        let viz = v(&["2026-10-01 Luz", "2026-11-02 Água"]);
        assert_eq!(montar(&Pedido { vizinhos: &viz, ..base }), v(&["2026-12-03 Aluguel", "Aluguel"]));
        let viz = v(&["Casa - Luz", "Casa - Água"]);
        assert_eq!(montar(&Pedido { vizinhos: &viz, ..base }), v(&["Casa - Aluguel", "Aluguel"]));
        let viz = v(&["Recibo 01", "Recibo 02", "outro"]);
        assert_eq!(montar(&Pedido { vizinhos: &viz, titulo: None, ..base }), v(&["Recibo 03"]));
        assert_eq!(montar(&Pedido { atual: "IMG_9", titulo: None, midia: Some("Foto"), ..base }), v(&["Foto 2026-12-03 09.05"]));
        // um nome que a pessoa escolheu não recebe numeração
        assert!(montar(&Pedido { atual: "Minha carta", vizinhos: &viz, titulo: None, ..base }).is_empty());
        // o título que já é o nome (ou de outro arquivo) não se repete
        assert!(montar(&Pedido { atual: "Aluguel", ..base }).is_empty());
    }
}
