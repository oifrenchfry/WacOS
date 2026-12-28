//! Contas sobre os pixels de uma imagem (BGRA pré-multiplicado, como o WIC entrega): girar, espelhar, recortar,
//! ajustar cor, varinha (Alfa Instantâneo) e tirar o fundo. Nada de Windows aqui (testado abaixo).

#[derive(Clone, Default, PartialEq)]
pub struct Img {
    pub w: u32,
    pub h: u32,
    pub px: Vec<u8>,
}

impl Img {
    pub fn nova(w: u32, h: u32) -> Img {
        Img { w, h, px: vec![0; w as usize * h as usize * 4] }
    }
    pub fn vazia(&self) -> bool {
        self.w == 0 || self.h == 0 || self.px.len() < self.w as usize * self.h as usize * 4
    }
    pub fn opaca(&self) -> bool {
        self.px.chunks_exact(4).all(|p| p[3] == 255)
    }
    fn i(&self, x: usize, y: usize) -> usize {
        (y * self.w as usize + x) * 4
    }
}

/// um quarto de volta no sentido horário, `n` vezes
pub fn girar(img: &Img, n: u8) -> Img {
    let n = n % 4;
    if n == 0 {
        return img.clone();
    }
    let (w, h) = (img.w as usize, img.h as usize);
    let (nw, nh) = if n == 2 { (w, h) } else { (h, w) };
    let mut o = Img::nova(nw as u32, nh as u32);
    for y in 0..h {
        for x in 0..w {
            let (dx, dy) = match n {
                1 => (h - 1 - y, x),
                2 => (w - 1 - x, h - 1 - y),
                _ => (y, w - 1 - x),
            };
            let d = o.i(dx, dy);
            let s = img.i(x, y);
            o.px[d..d + 4].copy_from_slice(&img.px[s..s + 4]);
        }
    }
    o
}

pub fn espelhar(img: &Img, horizontal: bool) -> Img {
    let (w, h) = (img.w as usize, img.h as usize);
    let mut o = Img::nova(img.w, img.h);
    for y in 0..h {
        for x in 0..w {
            let (dx, dy) = if horizontal { (w - 1 - x, y) } else { (x, h - 1 - y) };
            let d = o.i(dx, dy);
            let s = img.i(x, y);
            o.px[d..d + 4].copy_from_slice(&img.px[s..s + 4]);
        }
    }
    o
}

/// aplica a orientação do EXIF (1 a 8): o WIC devolve os pixels como a câmera os gravou
pub fn orientar(img: Img, orientacao: u16) -> Img {
    match orientacao {
        2 => espelhar(&img, true),
        3 => girar(&img, 2),
        4 => espelhar(&img, false),
        5 => espelhar(&girar(&img, 1), true),
        6 => girar(&img, 1),
        7 => espelhar(&girar(&img, 3), true),
        8 => girar(&img, 3),
        _ => img,
    }
}

pub fn recortar(img: &Img, x0: i32, y0: i32, x1: i32, y1: i32) -> Option<Img> {
    let (iw, ih) = (img.w as i32, img.h as i32);
    let (a, b) = (x0.min(x1).clamp(0, iw), y0.min(y1).clamp(0, ih));
    let (c, d) = (x0.max(x1).clamp(0, iw), y0.max(y1).clamp(0, ih));
    if c - a < 1 || d - b < 1 {
        return None;
    }
    let (w, h) = ((c - a) as usize, (d - b) as usize);
    let mut o = Img::nova(w as u32, h as u32);
    for y in 0..h {
        let s = img.i(a as usize, b as usize + y);
        o.px[y * w * 4..(y + 1) * w * 4].copy_from_slice(&img.px[s..s + w * 4]);
    }
    Some(o)
}

/// uma cópia com o lado maior em até `max` (média dos blocos): para prévias e para achar o fundo
pub fn reduzir(img: &Img, max: u32) -> Img {
    let passo = img.w.max(img.h).div_ceil(max.max(1)).max(1) as usize;
    if passo == 1 {
        return img.clone();
    }
    let (w, h) = ((img.w as usize / passo).max(1), (img.h as usize / passo).max(1));
    let mut o = Img::nova(w as u32, h as u32);
    for y in 0..h {
        for x in 0..w {
            let mut s = [0u32; 4];
            let mut n = 0;
            for yy in y * passo..((y + 1) * passo).min(img.h as usize) {
                for xx in x * passo..((x + 1) * passo).min(img.w as usize) {
                    let i = img.i(xx, yy);
                    for k in 0..4 {
                        s[k] += img.px[i + k] as u32;
                    }
                    n += 1;
                }
            }
            let d = o.i(x, y);
            for k in 0..4 {
                o.px[d + k] = (s[k] / n.max(1)) as u8;
            }
        }
    }
    o
}

/// sobre um fundo branco (JPEG, impressão e reconhecimento de texto não têm transparência)
pub fn sobre_branco(img: &Img) -> Img {
    let mut o = img.clone();
    for p in o.px.chunks_exact_mut(4) {
        let f = 255 - p[3];
        for k in 0..3 {
            p[k] = p[k].saturating_add(f);
        }
        p[3] = 255;
    }
    o
}

// ------------------------------------------------------------------ ajustar cor

/// os controles de Ajustar Cor; tudo em -1..1 (sépia e nitidez em 0..1), 0 = como está
#[derive(Clone, Copy, Default, PartialEq, Debug)]
pub struct Ajuste {
    pub exposicao: f32,
    pub contraste: f32,
    pub altas: f32,
    pub sombras: f32,
    pub saturacao: f32,
    pub temperatura: f32,
    pub tonalidade: f32,
    pub sepia: f32,
    pub nitidez: f32,
    /// Níveis Automáticos: o que vira preto e o que vira branco (0..1)
    pub preto: f32,
    pub branco: f32,
}

impl Ajuste {
    pub fn novo() -> Ajuste {
        Ajuste { branco: 1.0, ..Default::default() }
    }
}

/// os pontos de preto e branco que deixam só 0,5% dos pixels estourados de cada lado
pub fn niveis_automaticos(img: &Img) -> (f32, f32) {
    let mut h = [0u64; 256];
    let mut n = 0u64;
    for p in img.px.chunks_exact(4) {
        if p[3] < 128 {
            continue;
        }
        let a = p[3] as u32;
        let l = (p[2] as u32 * 54 + p[1] as u32 * 183 + p[0] as u32 * 19) / 256;
        h[(l * 255 / a).min(255) as usize] += 1;
        n += 1;
    }
    if n == 0 {
        return (0.0, 1.0);
    }
    let corte = n / 200;
    let mut s = 0;
    let lo = (0..256).find(|&i| {
        s += h[i];
        s > corte
    });
    s = 0;
    let hi = (0..256).rev().find(|&i| {
        s += h[i];
        s > corte
    });
    let (lo, hi) = (lo.unwrap_or(0) as f32 / 255.0, hi.unwrap_or(255) as f32 / 255.0);
    if hi - lo < 0.08 {
        (0.0, 1.0)
    } else {
        (lo, hi)
    }
}

pub fn ajustar(img: &Img, a: &Ajuste) -> Img {
    let ganho = 2f32.powf(a.exposicao * 1.5);
    let contraste = if a.contraste >= 0.0 { 1.0 + a.contraste * 1.5 } else { 1.0 + a.contraste * 0.7 };
    let vao = (a.branco - a.preto).max(0.01);
    // a curva de brilho é a mesma nos três canais: tabela
    let curva: Vec<f32> = (0..256)
        .map(|i| {
            let mut v = (i as f32 / 255.0 - a.preto) / vao;
            v *= ganho;
            v = (v - 0.5) * contraste + 0.5;
            let c = v.clamp(0.0, 1.0);
            v += a.sombras * 0.6 * (1.0 - c).powi(2) * c.sqrt();
            v += a.altas * 0.6 * c.powi(2) * (1.0 - c).sqrt();
            v
        })
        .collect();
    let sat = 1.0 + a.saturacao;
    let (qr, qb) = (1.0 + a.temperatura * 0.25, 1.0 - a.temperatura * 0.25);
    let qg = 1.0 - a.tonalidade * 0.2;
    let mut o = img.clone();
    for p in o.px.chunks_exact_mut(4) {
        let al = p[3] as u32;
        if al == 0 {
            continue;
        }
        let reta = |v: u8| ((v as u32 * 255 + al / 2) / al).min(255) as usize;
        let (mut r, mut g, mut b) = (curva[reta(p[2])] * qr, curva[reta(p[1])] * qg, curva[reta(p[0])] * qb);
        let l = 0.2126 * r + 0.7152 * g + 0.0722 * b;
        r = l + (r - l) * sat;
        g = l + (g - l) * sat;
        b = l + (b - l) * sat;
        if a.sepia > 0.0 {
            let (sr, sg, sb) = (0.393 * r + 0.769 * g + 0.189 * b, 0.349 * r + 0.686 * g + 0.168 * b, 0.272 * r + 0.534 * g + 0.131 * b);
            r += (sr - r) * a.sepia;
            g += (sg - g) * a.sepia;
            b += (sb - b) * a.sepia;
        }
        let volta = |v: f32| ((v.clamp(0.0, 1.0) * al as f32) + 0.5) as u8;
        p[0] = volta(b);
        p[1] = volta(g);
        p[2] = volta(r);
    }
    if a.nitidez > 0.0 {
        o = nitidez(&o, a.nitidez);
    }
    o
}

fn nitidez(img: &Img, f: f32) -> Img {
    let (w, h) = (img.w as usize, img.h as usize);
    let mut o = img.clone();
    if w < 3 || h < 3 {
        return o;
    }
    for y in 1..h - 1 {
        for x in 1..w - 1 {
            let i = img.i(x, y);
            for k in 0..3 {
                let c = img.px[i + k] as f32;
                let media = (img.px[i - 4 + k] as f32 + img.px[i + 4 + k] as f32 + img.px[i - w * 4 + k] as f32 + img.px[i + w * 4 + k] as f32) / 4.0;
                o.px[i + k] = (c + (c - media) * f * 2.0).clamp(0.0, img.px[i + 3] as f32) as u8;
            }
        }
    }
    o
}

// ------------------------------------------------------------------ varinha e fundo

fn dist(a: [i32; 4], b: [i32; 4]) -> i32 {
    let d: i32 = (0..4).map(|k| (a[k] - b[k]) * (a[k] - b[k])).sum();
    ((d / 3) as f32).sqrt() as i32
}
fn cor(img: &Img, i: usize) -> [i32; 4] {
    let p = &img.px[i * 4..i * 4 + 4];
    [p[0] as i32, p[1] as i32, p[2] as i32, p[3] as i32]
}
fn vizinhos(i: usize, w: usize, h: usize) -> impl Iterator<Item = usize> {
    let (x, y) = (i % w, i / w);
    [(x > 0).then(|| i - 1), (x + 1 < w).then(|| i + 1), (y > 0).then(|| i - w), (y + 1 < h).then(|| i + w)].into_iter().flatten()
}

/// Alfa Instantâneo: os pixels ligados a (x, y) com cor a até `tol` (0..255) da cor dele
pub fn varinha(img: &Img, x: i32, y: i32, tol: i32) -> Vec<bool> {
    let (w, h) = (img.w as usize, img.h as usize);
    let mut m = vec![false; w * h];
    if x < 0 || y < 0 || x as usize >= w || y as usize >= h {
        return m;
    }
    let s = y as usize * w + x as usize;
    let c0 = cor(img, s);
    let mut pilha = vec![s];
    m[s] = true;
    while let Some(i) = pilha.pop() {
        for v in vizinhos(i, w, h) {
            if !m[v] && dist(cor(img, v), c0) <= tol {
                m[v] = true;
                pilha.push(v);
            }
        }
    }
    m
}

/// deixa transparente o que está marcado
pub fn apagar(img: &Img, m: &[bool]) -> Img {
    let mut o = img.clone();
    for (p, &sim) in o.px.chunks_exact_mut(4).zip(m) {
        if sim {
            p.fill(0);
        }
    }
    o
}

/// o retângulo (x0, y0, x1, y1) do que não é transparente numa máscara
pub fn caixa_da_mascara(alfa: &[u8], w: u32) -> Option<(i32, i32, i32, i32)> {
    let w = w.max(1) as usize;
    let mut c: Option<(i32, i32, i32, i32)> = None;
    for (i, &v) in alfa.iter().enumerate() {
        if v > 16 {
            let (x, y) = ((i % w) as i32, (i / w) as i32);
            c = Some(match c {
                None => (x, y, x + 1, y + 1),
                Some(c) => (c.0.min(x), c.1.min(y), c.2.max(x + 1), c.3.max(y + 1)),
            });
        }
    }
    c
}

/// multiplica cada pixel pela máscara (0 = some)
pub fn com_mascara(img: &Img, alfa: &[u8]) -> Img {
    let mut o = img.clone();
    for (p, &m) in o.px.chunks_exact_mut(4).zip(alfa) {
        for v in p.iter_mut() {
            *v = ((*v as u32 * m as u32 + 127) / 255) as u8;
        }
    }
    o
}

/// amplia (bilinear) uma máscara de `dw`x`dh` para `w`x`h`
pub fn ampliar_mascara(m: &[u8], dw: u32, dh: u32, w: u32, h: u32) -> Vec<u8> {
    let (dw, dh, w, h) = (dw as usize, dh as usize, w as usize, h as usize);
    let mut o = vec![0u8; w * h];
    if dw == 0 || dh == 0 || m.len() < dw * dh {
        return o;
    }
    for y in 0..h {
        let fy = ((y as f32 + 0.5) * dh as f32 / h as f32 - 0.5).clamp(0.0, (dh - 1) as f32);
        let (y0, ty) = (fy as usize, fy.fract());
        let y1 = (y0 + 1).min(dh - 1);
        for x in 0..w {
            let fx = ((x as f32 + 0.5) * dw as f32 / w as f32 - 0.5).clamp(0.0, (dw - 1) as f32);
            let (x0, tx) = (fx as usize, fx.fract());
            let x1 = (x0 + 1).min(dw - 1);
            let a = m[y0 * dw + x0] as f32 * (1.0 - tx) + m[y0 * dw + x1] as f32 * tx;
            let b = m[y1 * dw + x0] as f32 * (1.0 - tx) + m[y1 * dw + x1] as f32 * tx;
            o[y * w + x] = (a * (1.0 - ty) + b * ty + 0.5) as u8;
        }
    }
    o
}

/// Remover Fundo sem modelo: o que se liga às bordas com as cores das bordas é fundo. Serve para fundos lisos ou
/// quase; devolve a máscara do primeiro plano (tamanho da imagem), ou None se não achar um assunto.
pub fn sujeito(img: &Img) -> Option<Vec<u8>> {
    let p = reduzir(img, 600);
    let (w, h) = (p.w as usize, p.h as usize);
    if w < 8 || h < 8 {
        return None;
    }
    let borda: Vec<usize> = (0..w).flat_map(|x| [x, (h - 1) * w + x]).chain((1..h - 1).flat_map(|y| [y * w, y * w + w - 1])).collect();
    // as cores da borda, em até 6 grupos (k-médias)
    let mut centros: Vec<[i32; 4]> = (0..6).map(|k| cor(&p, borda[k * (borda.len() - 1) / 5])).collect();
    let perto = |c: [i32; 4], centros: &[[i32; 4]]| centros.iter().enumerate().map(|(k, &z)| (dist(c, z), k)).min().unwrap_or((999, 0));
    let mut conta = vec![0usize; centros.len()];
    for _ in 0..8 {
        let mut soma = vec![[0i64; 4]; centros.len()];
        conta = vec![0; centros.len()];
        for &i in &borda {
            let c = cor(&p, i);
            let (_, k) = perto(c, &centros);
            for n in 0..4 {
                soma[k][n] += c[n] as i64;
            }
            conta[k] += 1;
        }
        for k in 0..centros.len() {
            if conta[k] > 0 {
                for n in 0..4 {
                    centros[k][n] = (soma[k][n] / conta[k] as i64) as i32;
                }
            }
        }
    }
    // grupos raros na borda (o assunto encostando nela) não são fundo
    let minimo = borda.len() / 25;
    let fundo_cores: Vec<[i32; 4]> = centros.iter().zip(&conta).filter(|(_, &n)| n > minimo).map(|(c, _)| *c).collect();
    if fundo_cores.is_empty() {
        return None;
    }
    let mut espalha: Vec<i32> = borda.iter().map(|&i| perto(cor(&p, i), &fundo_cores).0).collect();
    espalha.sort_unstable();
    let tol = (espalha[espalha.len() * 8 / 10] * 2 + 18).clamp(22, 60);
    let mut fundo = vec![false; w * h];
    let mut pilha = Vec::new();
    for &i in &borda {
        if !fundo[i] && perto(cor(&p, i), &fundo_cores).0 <= tol {
            fundo[i] = true;
            pilha.push(i);
        }
    }
    while let Some(i) = pilha.pop() {
        let ci = cor(&p, i);
        for v in vizinhos(i, w, h) {
            if fundo[v] {
                continue;
            }
            let c = cor(&p, v);
            let d = perto(c, &fundo_cores).0;
            // parecido com a borda, ou um degradê suave a partir de um pixel do fundo
            if d <= tol || (dist(c, ci) <= 6 && d <= tol * 2) {
                fundo[v] = true;
                pilha.push(v);
            }
        }
    }
    // ficam as partes grandes do primeiro plano (poeira e ruído saem)
    let mut grupo = vec![0u32; w * h];
    let mut tamanhos = vec![0usize];
    for s in 0..w * h {
        if fundo[s] || grupo[s] != 0 {
            continue;
        }
        let g = tamanhos.len() as u32;
        let mut n = 0;
        grupo[s] = g;
        pilha.push(s);
        while let Some(i) = pilha.pop() {
            n += 1;
            for v in vizinhos(i, w, h) {
                if !fundo[v] && grupo[v] == 0 {
                    grupo[v] = g;
                    pilha.push(v);
                }
            }
        }
        tamanhos.push(n);
    }
    let maior = tamanhos.iter().copied().max().unwrap_or(0);
    let m: Vec<u8> = grupo.iter().map(|&g| if g > 0 && tamanhos[g as usize] * 10 >= maior { 255 } else { 0 }).collect();
    let frente = m.iter().filter(|&&v| v > 0).count();
    if frente * 100 < w * h || frente * 100 > w * h * 97 {
        return None;
    }
    // borda suave: média 3x3
    let mut s = m.clone();
    for y in 1..h - 1 {
        for x in 1..w - 1 {
            let mut t = 0u32;
            for yy in y - 1..=y + 1 {
                for xx in x - 1..=x + 1 {
                    t += m[yy * w + xx] as u32;
                }
            }
            s[y * w + x] = (t / 9) as u8;
        }
    }
    Some(ampliar_mascara(&s, p.w, p.h, img.w, img.h))
}

/// aparência escura para PDF: inverte a claridade e mantém o matiz (branco vira quase preto, vermelho segue vermelho)
pub fn escurecer(px: &mut [u8]) {
    for p in px.chunks_exact_mut(4) {
        let (hi, lo) = (p[0].max(p[1]).max(p[2]) as i32, p[0].min(p[1]).min(p[2]) as i32);
        let d = 255 - hi - lo;
        for k in 0..3 {
            // o branco para em 0x1E (o cinza das janelas escuras), o preto em 0xE6
            let v = (p[k] as i32 + d).clamp(0, 255);
            p[k] = (30 + v * 200 / 255) as u8;
        }
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    fn quadro(w: u32, h: u32, f: impl Fn(u32, u32) -> [u8; 4]) -> Img {
        let mut i = Img::nova(w, h);
        for y in 0..h {
            for x in 0..w {
                let k = ((y * w + x) * 4) as usize;
                i.px[k..k + 4].copy_from_slice(&f(x, y));
            }
        }
        i
    }

    #[test]
    fn girar_e_orientar() {
        let i = quadro(3, 2, |x, y| [x as u8, y as u8, 0, 255]);
        let r = girar(&i, 1);
        assert_eq!((r.w, r.h), (2, 3));
        // o canto de baixo à esquerda vai para cima à esquerda
        assert_eq!(&r.px[0..2], &[0, 1]);
        assert!(girar(&r, 3) == i);
        assert!(espelhar(&espelhar(&i, true), true) == i);
        assert!(orientar(i.clone(), 6) == r);
        assert!(orientar(i.clone(), 1) == i);
        for o in 1..=8 {
            let v = orientar(i.clone(), o);
            assert_eq!((v.w, v.h), if o >= 5 { (2, 3) } else { (3, 2) });
        }
    }

    #[test]
    fn recortar_dentro() {
        let i = quadro(10, 10, |x, y| [x as u8, y as u8, 0, 255]);
        let c = recortar(&i, 8, 9, 2, 3).unwrap();
        assert_eq!((c.w, c.h, c.px[0], c.px[1]), (6, 6, 2, 3));
        assert!(recortar(&i, 20, 20, 30, 30).is_none());
    }

    #[test]
    fn ajuste_neutro_nao_muda() {
        let i = quadro(16, 16, |x, y| [(x * 16) as u8, (y * 16) as u8, 128, 255]);
        let n = ajustar(&i, &Ajuste::novo());
        assert!(i.px.iter().zip(&n.px).all(|(a, b)| a.abs_diff(*b) <= 1));
        let claro = ajustar(&i, &Ajuste { exposicao: 0.5, ..Ajuste::novo() });
        assert!(claro.px[4 * 17] >= i.px[4 * 17] && claro.px != i.px);
        let cinza = ajustar(&i, &Ajuste { saturacao: -1.0, ..Ajuste::novo() });
        assert!(cinza.px.chunks_exact(4).all(|p| p[0].abs_diff(p[2]) <= 1));
    }

    #[test]
    fn varinha_e_fundo() {
        // um disco vermelho num fundo quase branco com um degradê leve
        let i = quadro(200, 150, |x, y| {
            let d = (x as f32 - 100.0).hypot(y as f32 - 75.0);
            if d < 40.0 {
                [30, 30, 200, 255]
            } else {
                [(235 + x / 20) as u8, 240, 240, 255]
            }
        });
        let m = varinha(&i, 0, 0, 30);
        assert!(m[0] && !m[75 * 200 + 100]);
        let a = apagar(&i, &m);
        assert_eq!(a.px[3], 0);
        let s = sujeito(&i).expect("assunto");
        assert!(s[75 * 200 + 100] > 250);
        assert_eq!(s[0], 0);
        assert_eq!(s[149 * 200 + 199], 0);
        let c = caixa_da_mascara(&s, 200).unwrap();
        assert!((c.0 - 60).abs() < 4 && (c.2 - 140).abs() < 4, "{c:?}");
        // uma imagem lisa não tem assunto
        assert!(sujeito(&quadro(50, 50, |_, _| [200, 200, 200, 255])).is_none());
    }

    #[test]
    fn escuro() {
        let mut p = [255, 255, 255, 255, 0, 0, 0, 255, 0, 0, 255, 255];
        escurecer(&mut p);
        assert!(p[0] < 40 && p[4] > 220);
        assert!(p[10] > p[9], "vermelho continua vermelho");
    }
}
