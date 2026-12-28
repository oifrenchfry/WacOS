//! Os metadados de uma foto, direto nos bytes: ler o EXIF (orientação, câmera, onde foi tirada), tirar a
//! localização sem regravar a imagem e levar os metadados para o JPEG salvo. Nada de Windows aqui (testado abaixo).

#[derive(Default, Debug, Clone)]
pub struct Exif {
    pub orientacao: u16,
    pub fabricante: String,
    pub modelo: String,
    pub programa: String,
    pub data: String,
    pub lente: String,
    pub exposicao: String,
    pub abertura: String,
    pub iso: String,
    pub focal: String,
    /// (latitude, longitude) em graus
    pub gps: Option<(f64, f64)>,
}

#[derive(Clone, Copy)]
struct Tiff<'a> {
    b: &'a [u8],
    le: bool,
}

impl<'a> Tiff<'a> {
    fn novo(b: &'a [u8]) -> Option<Tiff<'a>> {
        let le = match b.get(0..4)? {
            [b'I', b'I', 42, 0] => true,
            [b'M', b'M', 0, 42] => false,
            _ => return None,
        };
        Some(Tiff { b, le })
    }
    fn u16(&self, i: usize) -> Option<u16> {
        let v: [u8; 2] = self.b.get(i..i.checked_add(2)?)?.try_into().ok()?;
        Some(if self.le { u16::from_le_bytes(v) } else { u16::from_be_bytes(v) })
    }
    fn u32(&self, i: usize) -> Option<u32> {
        let v: [u8; 4] = self.b.get(i..i.checked_add(4)?)?.try_into().ok()?;
        Some(if self.le { u32::from_le_bytes(v) } else { u32::from_be_bytes(v) })
    }
    /// as entradas de um diretório: (posição da entrada, etiqueta, tipo, quantos, onde estão os dados, tamanho)
    fn entradas(&self, ifd: usize) -> Vec<(usize, u16, u16, usize, usize, usize)> {
        let n = self.u16(ifd).unwrap_or(0).min(512) as usize;
        (0..n)
            .filter_map(|k| {
                let e = ifd + 2 + k * 12;
                let (tag, tipo, q) = (self.u16(e)?, self.u16(e + 2)?, self.u32(e + 4)? as usize);
                let um = match tipo {
                    1 | 2 | 6 | 7 => 1,
                    3 | 8 => 2,
                    4 | 9 | 11 => 4,
                    5 | 10 | 12 => 8,
                    _ => return None,
                };
                let tam = q.checked_mul(um)?;
                let onde = if tam <= 4 { e + 8 } else { self.u32(e + 8)? as usize };
                (onde.checked_add(tam)? <= self.b.len()).then_some((e, tag, tipo, q, onde, tam))
            })
            .collect()
    }
    fn texto(&self, onde: usize, tam: usize) -> String {
        let v = &self.b[onde..onde + tam];
        String::from_utf8_lossy(v.split(|&c| c == 0).next().unwrap_or(&[])).trim().to_string()
    }
    fn inteiro(&self, tipo: u16, onde: usize) -> Option<u32> {
        match tipo {
            3 => self.u16(onde).map(u32::from),
            4 => self.u32(onde),
            _ => None,
        }
    }
    fn fracao(&self, onde: usize, i: usize) -> Option<(f64, u32, u32)> {
        let (n, d) = (self.u32(onde + i * 8)?, self.u32(onde + i * 8 + 4)?);
        (d != 0).then(|| (n as f64 / d as f64, n, d))
    }
}

/// onde começa e termina o bloco TIFF do EXIF dentro do arquivo
fn bloco(b: &[u8]) -> Option<(usize, usize)> {
    if Tiff::novo(b).is_some() {
        return Some((0, b.len()));
    }
    if b.starts_with(&[0xFF, 0xD8]) {
        for (marca, ini, fim) in segmentos(b) {
            if marca == 0xE1 && b[ini + 4..fim].starts_with(b"Exif\0\0") {
                return Some((ini + 10, fim));
            }
        }
        return None;
    }
    if b.starts_with(b"\x89PNG\r\n\x1a\n") {
        return pedacos_png(b).into_iter().find(|p| &p.0 == b"eXIf").map(|p| (p.1 + 8, p.2 - 4));
    }
    // HEIC e WebP: o EXIF vem inteiro num item; procura o cabeçalho
    let i = b.windows(6).position(|w| w == b"Exif\0\0")?;
    Some((i + 6, b.len()))
}

/// os segmentos de um JPEG antes dos dados comprimidos: (marcador, início, fim)
fn segmentos(b: &[u8]) -> Vec<(u8, usize, usize)> {
    let mut v = Vec::new();
    let mut i = 2;
    while i + 4 <= b.len() && b[i] == 0xFF {
        let m = b[i + 1];
        if m == 0xDA || m == 0xD9 {
            break;
        }
        let n = u16::from_be_bytes([b[i + 2], b[i + 3]]) as usize;
        if n < 2 || i + 2 + n > b.len() {
            break;
        }
        v.push((m, i, i + 2 + n));
        i += 2 + n;
    }
    v
}

fn pedacos_png(b: &[u8]) -> Vec<([u8; 4], usize, usize)> {
    let mut v = Vec::new();
    let mut i = 8;
    while i + 12 <= b.len() {
        let n = u32::from_be_bytes([b[i], b[i + 1], b[i + 2], b[i + 3]]) as usize;
        let Some(fim) = i.checked_add(12 + n).filter(|&f| f <= b.len()) else { break };
        v.push(([b[i + 4], b[i + 5], b[i + 6], b[i + 7]], i, fim));
        i = fim;
    }
    v
}

fn graus(t: &Tiff, onde: usize, q: usize) -> Option<f64> {
    if q < 3 {
        return None;
    }
    Some(t.fracao(onde, 0)?.0 + t.fracao(onde, 1)?.0 / 60.0 + t.fracao(onde, 2)?.0 / 3600.0)
}

pub fn ler(b: &[u8]) -> Option<Exif> {
    let (ini, fim) = bloco(b)?;
    let t = Tiff::novo(b.get(ini..fim)?)?;
    let mut x = Exif { orientacao: 1, ..Default::default() };
    let mut sub = None;
    let mut gps = None;
    for (_, tag, tipo, _, onde, tam) in t.entradas(t.u32(4)? as usize) {
        match tag {
            0x010F => x.fabricante = t.texto(onde, tam),
            0x0110 => x.modelo = t.texto(onde, tam),
            0x0112 => x.orientacao = t.inteiro(tipo, onde).unwrap_or(1) as u16,
            0x0131 => x.programa = t.texto(onde, tam),
            0x0132 => x.data = t.texto(onde, tam),
            0x8769 => sub = t.inteiro(tipo, onde),
            0x8825 => gps = t.inteiro(tipo, onde),
            _ => {}
        }
    }
    if let Some(s) = sub {
        for (_, tag, tipo, _, onde, tam) in t.entradas(s as usize) {
            match tag {
                0x829A => {
                    if let Some((v, _, _)) = t.fracao(onde, 0) {
                        x.exposicao = if v > 0.0 && v < 1.0 { format!("1/{} s", (1.0 / v).round()) } else { format!("{v} s") };
                    }
                }
                0x829D => x.abertura = t.fracao(onde, 0).map(|v| format!("f/{:.1}", v.0)).unwrap_or_default(),
                0x8827 => x.iso = t.inteiro(tipo, onde).map(|v| v.to_string()).unwrap_or_default(),
                0x9003 => x.data = t.texto(onde, tam),
                0x920A => x.focal = t.fracao(onde, 0).map(|v| format!("{:.0} mm", v.0)).unwrap_or_default(),
                0xA434 => x.lente = t.texto(onde, tam),
                _ => {}
            }
        }
    }
    if let Some(g) = gps {
        let (mut lat, mut lon, mut s, mut o) = (None, None, false, false);
        for (_, tag, _, q, onde, tam) in t.entradas(g as usize) {
            match tag {
                1 => s = t.texto(onde, tam) == "S",
                2 => lat = graus(&t, onde, q),
                3 => o = t.texto(onde, tam) == "W",
                4 => lon = graus(&t, onde, q),
                _ => {}
            }
        }
        if let (Some(a), Some(b)) = (lat, lon) {
            x.gps = Some((if s { -a } else { a }, if o { -b } else { b }));
        }
    }
    Some(x)
}

/// zera o diretório GPS e tira o ponteiro para ele, no próprio bloco (nada muda de tamanho)
fn limpar_gps(bloco: &mut [u8]) -> bool {
    let Some(t) = Tiff::novo(bloco) else { return false };
    let Some(ifd0) = t.u32(4).map(|v| v as usize) else { return false };
    let le = t.le;
    let Some(&(entrada, _, tipo, _, onde, _)) = t.entradas(ifd0).iter().find(|e| e.1 == 0x8825) else { return false };
    let Some(g) = t.inteiro(tipo, onde).map(|v| v as usize) else { return false };
    let mut zerar: Vec<(usize, usize)> = t.entradas(g).iter().map(|e| (e.4, e.5)).collect();
    let n = t.u16(g).unwrap_or(0).min(512) as usize;
    zerar.push((g, 2 + n * 12 + 4));
    let n0 = t.u16(ifd0).unwrap_or(0) as usize;
    let fim0 = ifd0 + 2 + n0 * 12 + 4;
    for (i, q) in zerar {
        let f = (i + q).min(bloco.len());
        if i < f {
            bloco[i..f].fill(0);
        }
    }
    if fim0 <= bloco.len() && entrada + 12 <= fim0 {
        bloco.copy_within(entrada + 12..fim0, entrada);
        bloco[fim0 - 12..fim0].fill(0);
        let v = (n0 - 1) as u16;
        bloco[ifd0..ifd0 + 2].copy_from_slice(&if le { v.to_le_bytes() } else { v.to_be_bytes() });
    }
    true
}

fn crc32(b: &[u8]) -> u32 {
    let mut c = !0u32;
    for &x in b {
        c ^= x as u32;
        for _ in 0..8 {
            c = (c >> 1) ^ (0xEDB8_8320 & 0u32.wrapping_sub(c & 1));
        }
    }
    !c
}

fn tem(b: &[u8], x: &[u8]) -> bool {
    b.windows(x.len()).any(|w| w == x)
}

/// o arquivo sem a localização (EXIF e XMP), sem regravar os pixels; None se não havia ou o formato não dá
pub fn remover_gps(b: &[u8]) -> Option<Vec<u8>> {
    let jpeg = b.starts_with(&[0xFF, 0xD8]);
    let png = b.starts_with(b"\x89PNG\r\n\x1a\n");
    if !jpeg && !png && Tiff::novo(b).is_none() {
        return None;
    }
    let mut o = b.to_vec();
    let mut mudou = false;
    if let Some((i, f)) = bloco(b) {
        mudou = limpar_gps(&mut o[i..f]);
        if mudou && png {
            if let Some(p) = pedacos_png(b).into_iter().find(|p| &p.0 == b"eXIf") {
                let c = crc32(&o[p.1 + 4..p.2 - 4]);
                o[p.2 - 4..p.2].copy_from_slice(&c.to_be_bytes());
            }
        }
    }
    // o XMP repete a localização: o segmento (ou pedaço) com GPS sai inteiro
    let fora: Vec<(usize, usize)> = if jpeg {
        segmentos(&o).into_iter().filter(|s| s.0 == 0xE1 && !o[s.1 + 4..s.2].starts_with(b"Exif\0\0") && tem(&o[s.1..s.2], b"GPSL")).map(|s| (s.1, s.2)).collect()
    } else if png {
        pedacos_png(&o).into_iter().filter(|p| (&p.0 == b"iTXt" || &p.0 == b"tEXt") && tem(&o[p.1..p.2], b"GPSL")).map(|p| (p.1, p.2)).collect()
    } else {
        Vec::new()
    };
    for &(i, f) in fora.iter().rev() {
        o.drain(i..f);
        mudou = true;
    }
    mudou.then_some(o)
}

/// o EXIF para a imagem regravada: já está de pé (orientação 1) e sem a miniatura, que mostraria a imagem antiga
/// (o que foi recortado ou ocultado)
fn preparar(bloco: &mut [u8]) {
    let Some(t) = Tiff::novo(bloco) else { return };
    let Some(ifd0) = t.u32(4).map(|v| v as usize) else { return };
    let le = t.le;
    let orient = t.entradas(ifd0).iter().find(|e| e.1 == 0x0112).map(|e| e.4);
    let n0 = t.u16(ifd0).unwrap_or(0) as usize;
    let prox = ifd0 + 2 + n0 * 12;
    let ifd1 = t.u32(prox).unwrap_or(0) as usize;
    let mut zerar = Vec::new();
    if ifd1 != 0 {
        let e = t.entradas(ifd1);
        let v = |tag: u16| e.iter().find(|x| x.1 == tag).and_then(|x| t.inteiro(x.2, x.4)).map(|v| v as usize);
        if let (Some(i), Some(n)) = (v(0x0201), v(0x0202)) {
            zerar.push((i, n));
        }
        zerar.extend(e.iter().map(|x| (x.4, x.5)));
        zerar.push((ifd1, 2 + e.len() * 12 + 4));
    }
    for (i, n) in zerar {
        let f = i.saturating_add(n).min(bloco.len());
        if i < f {
            bloco[i..f].fill(0);
        }
    }
    if prox + 4 <= bloco.len() {
        bloco[prox..prox + 4].fill(0);
    }
    if let Some(o) = orient.filter(|&o| o + 2 <= bloco.len()) {
        bloco[o..o + 2].copy_from_slice(&if le { 1u16.to_le_bytes() } else { 1u16.to_be_bytes() });
    }
}

/// `novo` (JPEG recém-codificado) com o EXIF e o perfil de cor do original
pub fn levar_metadados(original: &[u8], novo: &[u8]) -> Vec<u8> {
    if !original.starts_with(&[0xFF, 0xD8]) || !novo.starts_with(&[0xFF, 0xD8]) {
        return novo.to_vec();
    }
    let mut extra = Vec::new();
    for (m, i, f) in segmentos(original) {
        let dados = &original[i + 4..f];
        if m == 0xE1 && dados.starts_with(b"Exif\0\0") {
            let mut s = original[i..f].to_vec();
            preparar(&mut s[10..]);
            extra.extend(s);
        } else if m == 0xE2 && dados.starts_with(b"ICC_PROFILE\0") {
            extra.extend_from_slice(&original[i..f]);
        }
    }
    let mut o = vec![0xFF, 0xD8];
    o.extend(extra);
    // o JFIF e o EXIF que o codificador pôs ficam de fora quando há os do original
    let mut resto = 2;
    for (m, i, f) in segmentos(novo) {
        if m == 0xE1 && novo[i + 4..f].starts_with(b"Exif\0\0") {
            o.extend_from_slice(&novo[resto..i]);
            resto = f;
        }
    }
    o.extend_from_slice(&novo[resto..]);
    o
}

/// as marcas que os geradores de imagem gravam (IPTC DigitalSourceType, também dentro do C2PA)
pub fn gerado_por_ia(b: &[u8]) -> bool {
    tem(b, b"trainedAlgorithmicMedia") || tem(b, b"compositeWithTrainedAlgorithmicMedia") || tem(b, b"algorithmicMedia")
}

#[cfg(test)]
mod testes {
    use super::*;

    /// um TIFF little-endian com orientação, fabricante e GPS
    fn tiff() -> Vec<u8> {
        let mut b = vec![b'I', b'I', 42, 0, 8, 0, 0, 0];
        let ent = |b: &mut Vec<u8>, tag: u16, tipo: u16, q: u32, v: u32| {
            b.extend(tag.to_le_bytes());
            b.extend(tipo.to_le_bytes());
            b.extend(q.to_le_bytes());
            b.extend(v.to_le_bytes());
        };
        // IFD0 em 8: 3 entradas = 2 + 36 + 4 = 42 -> termina em 50
        b.extend(3u16.to_le_bytes());
        ent(&mut b, 0x010F, 2, 6, 50);
        ent(&mut b, 0x0112, 3, 1, 6);
        ent(&mut b, 0x8825, 4, 1, 56);
        b.extend(0u32.to_le_bytes());
        b.extend(b"Apple\0");
        // GPS IFD em 56: 4 entradas = 2 + 48 + 4 = 54 -> dados em 110
        b.extend(4u16.to_le_bytes());
        ent(&mut b, 1, 2, 2, u32::from_le_bytes(*b"S\0\0\0"));
        ent(&mut b, 2, 5, 3, 110);
        ent(&mut b, 3, 2, 2, u32::from_le_bytes(*b"W\0\0\0"));
        ent(&mut b, 4, 5, 3, 134);
        b.extend(0u32.to_le_bytes());
        for v in [23u32, 1, 30, 1, 0, 1, 46, 1, 36, 1, 0, 1] {
            b.extend(v.to_le_bytes());
        }
        b
    }

    fn jpeg() -> Vec<u8> {
        let mut exif = b"Exif\0\0".to_vec();
        exif.extend(tiff());
        let mut j = vec![0xFF, 0xD8, 0xFF, 0xE1];
        j.extend(((exif.len() + 2) as u16).to_be_bytes());
        j.extend(exif);
        j.extend([0xFF, 0xDA, 0, 2, 1, 2, 3, 0xFF, 0xD9]);
        j
    }

    #[test]
    fn ler_e_remover() {
        let j = jpeg();
        let x = ler(&j).unwrap();
        assert_eq!((x.orientacao, x.fabricante.as_str()), (6, "Apple"));
        let (lat, lon) = x.gps.unwrap();
        assert!((lat + 23.5).abs() < 1e-9 && (lon + 46.6).abs() < 1e-9);
        let s = remover_gps(&j).unwrap();
        assert_eq!(s.len(), j.len());
        let y = ler(&s).unwrap();
        assert!(y.gps.is_none());
        assert_eq!((y.orientacao, y.fabricante.as_str()), (6, "Apple"));
        // os números da localização saíram do arquivo
        assert!(!tem(&s, &[23, 0, 0, 0, 1, 0, 0, 0, 30, 0, 0, 0]));
        assert!(remover_gps(&s).is_none());
    }

    #[test]
    fn metadados_no_jpeg_novo() {
        let novo = vec![0xFF, 0xD8, 0xFF, 0xE0, 0, 4, 9, 9, 0xFF, 0xDA, 0, 2, 7, 0xFF, 0xD9];
        let s = levar_metadados(&jpeg(), &novo);
        let x = ler(&s).unwrap();
        assert_eq!((x.orientacao, x.fabricante.as_str()), (1, "Apple"));
        assert!(s.ends_with(&[0xFF, 0xDA, 0, 2, 7, 0xFF, 0xD9]));
    }

    #[test]
    fn lixo_nao_quebra() {
        for b in [&b""[..], b"II*\0", b"\xFF\xD8\xFF\xE1\xFF\xFF", b"MM\0*\xFF\xFF\xFF\xFF"] {
            let _ = ler(b);
            let _ = remover_gps(b);
        }
    }
}
