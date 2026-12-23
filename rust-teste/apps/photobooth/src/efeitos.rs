//! Os efeitos do Photo Booth do Mac: os de cor (Sépia, Preto e Branco, Brilho, Gibi, Lápis de Cor, Térmico, Pop Art,
//! Raio X) e as distorções (Abaulado, Afundado, Redemoinho, Aperto, Espelho, Olho de Peixe, Esticado, Túnel de Luz).
//! Tudo sobre quadros BGRA de cima para baixo, sem depender do Windows.

/// 0 = sem efeito; a ordem é a das duas páginas da grade do Mac (o meio de cada uma é o "Normal")
pub const NOMES: [&str; 17] = ["Normal", "Sépia", "Preto e Branco", "Brilho Suave", "Gibi", "Lápis de Cor", "Térmico", "Pop Art", "Raio X", "Abaulado", "Afundado", "Redemoinho", "Aperto", "Espelho", "Olho de Peixe", "Esticado", "Túnel de Luz"];

/// as duas páginas 3 x 3 (índices em NOMES)
pub const PAGINAS: [[usize; 9]; 2] = [[1, 2, 3, 4, 0, 5, 6, 7, 8], [9, 10, 11, 12, 0, 13, 14, 15, 16]];

fn luma(p: &[u8]) -> f32 {
    p[2] as f32 * 0.299 + p[1] as f32 * 0.587 + p[0] as f32 * 0.114
}

fn por(d: &mut [u8], r: f32, g: f32, b: f32) {
    d[0] = b.clamp(0.0, 255.0) as u8;
    d[1] = g.clamp(0.0, 255.0) as u8;
    d[2] = r.clamp(0.0, 255.0) as u8;
    d[3] = 255;
}

/// a cor do mapa de calor para a luminosidade 0..255: preto, azul, roxo, vermelho, amarelo, branco
fn calor(v: f32) -> (f32, f32, f32) {
    const C: [(f32, f32, f32); 6] = [(0.0, 0.0, 20.0), (25.0, 20.0, 180.0), (150.0, 0.0, 170.0), (235.0, 45.0, 30.0), (255.0, 215.0, 0.0), (255.0, 255.0, 235.0)];
    let t = (v / 255.0).clamp(0.0, 1.0) * 5.0;
    let i = (t as usize).min(4);
    let f = t - i as f32;
    let (a, b) = (C[i], C[i + 1]);
    (a.0 + (b.0 - a.0) * f, a.1 + (b.1 - a.1) * f, a.2 + (b.2 - a.2) * f)
}

/// a força do contorno no pixel (diferença de luminosidade com os vizinhos)
fn borda(src: &[u8], w: usize, h: usize, x: usize, y: usize) -> f32 {
    let l = |x: usize, y: usize| luma(&src[(y * w + x) * 4..]);
    let (xa, xb) = (x.saturating_sub(1), (x + 1).min(w - 1));
    let (ya, yb) = (y.saturating_sub(1), (y + 1).min(h - 1));
    (l(xb, y) - l(xa, y)).abs() + (l(x, yb) - l(x, ya)).abs()
}

/// de onde vem o pixel (x, y) de uma distorção; None se `e` não é uma distorção
fn origem(e: usize, x: f32, y: f32, w: f32, h: f32) -> Option<(f32, f32)> {
    let (cx, cy) = (w / 2.0, h / 2.0);
    let (dx, dy) = (x - cx, y - cy);
    let raio = w.min(h) * 0.5;
    let r = (dx * dx + dy * dy).sqrt();
    // o ponto à distância k*r do centro
    let radial = |k: f32| (cx + dx * k, cy + dy * k);
    Some(match e {
        9 if r < raio => radial((r / raio).max(0.001).powf(0.6)),
        10 if r < raio => radial((r / raio).max(0.001).powf(-0.35)),
        11 if r < raio => {
            let a = (1.0 - r / raio).powi(2) * 3.0;
            let (s, c) = a.sin_cos();
            (cx + dx * c - dy * s, cy + dx * s + dy * c)
        }
        9 | 10 | 11 => (x, y),
        12 => (cx + dx * (1.0 + 0.7 * (-(dx / raio).powi(2) * 2.0).exp()), y),
        13 => (if dx > 0.0 { cx - dx } else { x }, y),
        14 => {
            let canto = (cx * cx + cy * cy).sqrt();
            radial(0.35 + 0.65 * (r / canto).powi(2))
        }
        15 => (cx + dx * (dx.abs() / cx).max(0.001).powf(0.6), y),
        16 => {
            let limite = raio * 0.62;
            if r > limite {
                radial(limite / r)
            } else {
                (x, y)
            }
        }
        _ => return None,
    })
}

/// aplica o efeito `e` de `src` em `dst` (os dois w x h)
pub fn aplicar(e: usize, w: usize, h: usize, src: &[u8], dst: &mut [u8]) {
    let n = w * h * 4;
    if w == 0 || h == 0 || src.len() < n || dst.len() < n {
        return;
    }
    let (src, dst) = (&src[..n], &mut dst[..n]);
    if (9..=16).contains(&e) {
        let (wf, hf) = (w as f32, h as f32);
        for (y, linha) in dst.chunks_exact_mut(w * 4).enumerate() {
            for (x, d) in linha.chunks_exact_mut(4).enumerate() {
                let (ox, oy) = origem(e, x as f32 + 0.5, y as f32 + 0.5, wf, hf).unwrap_or((x as f32, y as f32));
                let (ox, oy) = ((ox.max(0.0) as usize).min(w - 1), (oy.max(0.0) as usize).min(h - 1));
                let o = (oy * w + ox) * 4;
                d.copy_from_slice(&src[o..o + 4]);
            }
        }
        return;
    }
    // Brilho: a imagem em blocos (desfocada) somada por cima
    const B: usize = 8;
    let (bw, bh) = (w.div_ceil(B), h.div_ceil(B));
    let mut blocos = Vec::new();
    if e == 3 {
        let mut soma = vec![[0u32; 4]; bw * bh];
        for y in 0..h {
            for x in 0..w {
                let p = &src[(y * w + x) * 4..];
                let s = &mut soma[(y / B) * bw + x / B];
                for k in 0..3 {
                    s[k] += p[k] as u32;
                }
                s[3] += 1;
            }
        }
        blocos = soma.iter().map(|s| [s[0] as f32 / s[3] as f32, s[1] as f32 / s[3] as f32, s[2] as f32 / s[3] as f32]).collect();
    }
    for y in 0..h {
        for x in 0..w {
            let i = (y * w + x) * 4;
            let p = &src[i..i + 4];
            let (b, g, r) = (p[0] as f32, p[1] as f32, p[2] as f32);
            let l = luma(p);
            let d = &mut dst[i..i + 4];
            match e {
                1 => por(d, l * 1.07 + 20.0, l * 0.87 + 10.0, l * 0.62),
                2 => {
                    let v = (l - 128.0) * 1.15 + 128.0;
                    por(d, v, v, v)
                }
                3 => {
                    // o bloco interpolado com os vizinhos, para não aparecer a grade
                    let (fx, fy) = (((x as f32 + 0.5) / B as f32 - 0.5).max(0.0), ((y as f32 + 0.5) / B as f32 - 0.5).max(0.0));
                    let (x0, y0) = ((fx as usize).min(bw - 1), (fy as usize).min(bh - 1));
                    let (x1, y1) = ((x0 + 1).min(bw - 1), (y0 + 1).min(bh - 1));
                    let (tx, ty) = (fx.fract(), fy.fract());
                    let mut c = [0f32; 3];
                    for (k, c) in c.iter_mut().enumerate() {
                        let a = blocos[y0 * bw + x0][k] * (1.0 - tx) + blocos[y0 * bw + x1][k] * tx;
                        let z = blocos[y1 * bw + x0][k] * (1.0 - tx) + blocos[y1 * bw + x1][k] * tx;
                        let borrao = a * (1.0 - ty) + z * ty;
                        let v = [b, g, r][k];
                        // tela (screen) a 60%
                        *c = v + (255.0 - v) * borrao / 255.0 * 0.6;
                    }
                    por(d, c[2], c[1], c[0])
                }
                4 => {
                    let k = if borda(src, w, h, x, y) > 48.0 { 0.15 } else { 1.0 };
                    let q = |v: f32| ((v / 64.0).floor() * 72.0 + 24.0) * k;
                    por(d, q(r), q(g), q(b))
                }
                5 => {
                    let t = (borda(src, w, h, x, y) / 70.0).min(1.0);
                    let c = |v: f32| (255.0 - (255.0 - v) * 0.35) * (1.0 - t * 0.75);
                    por(d, c(r), c(g), c(b))
                }
                6 => {
                    let (r, g, b) = calor(l);
                    por(d, r, g, b)
                }
                7 => {
                    // quatro cópias, cada uma numa cor
                    let (sx, sy) = ((x * 2) % w, (y * 2) % h);
                    let v = luma(&src[(sy * w + sx) * 4..]);
                    const T: [[(f32, f32, f32); 2]; 4] = [
                        [(120.0, 0.0, 130.0), (255.0, 225.0, 0.0)],
                        [(0.0, 60.0, 150.0), (255.0, 130.0, 170.0)],
                        [(160.0, 20.0, 40.0), (120.0, 230.0, 200.0)],
                        [(0.0, 100.0, 60.0), (255.0, 170.0, 40.0)],
                    ];
                    let [a, z] = T[(y * 2 / h).min(1) * 2 + (x * 2 / w).min(1)];
                    let t = ((v - 60.0) / 140.0).clamp(0.0, 1.0);
                    por(d, a.0 + (z.0 - a.0) * t, a.1 + (z.1 - a.1) * t, a.2 + (z.2 - a.2) * t)
                }
                8 => {
                    let v = 255.0 - l;
                    por(d, v * 0.82, v * 0.95, v * 1.08)
                }
                _ => d.copy_from_slice(p),
            }
        }
    }
}

/// uma miniatura do quadro (vizinho mais próximo), para a grade de efeitos
pub fn reduzir(w: usize, h: usize, src: &[u8], nw: usize, nh: usize) -> Vec<u8> {
    let mut out = vec![0u8; nw * nh * 4];
    if w == 0 || h == 0 || src.len() < w * h * 4 {
        return out;
    }
    for y in 0..nh {
        for x in 0..nw {
            let s = ((y * h / nh) * w + x * w / nw) * 4;
            out[(y * nw + x) * 4..(y * nw + x) * 4 + 4].copy_from_slice(&src[s..s + 4]);
        }
    }
    out
}

#[cfg(test)]
mod testes {
    use super::*;

    fn quadro(w: usize, h: usize) -> Vec<u8> {
        (0..w * h).flat_map(|i| [(i * 7 % 256) as u8, (i * 13 % 256) as u8, (i % 256) as u8, 255]).collect()
    }

    #[test]
    fn todos_os_efeitos_em_tamanhos_estranhos() {
        for (w, h) in [(1, 1), (2, 3), (17, 9), (64, 36)] {
            let src = quadro(w, h);
            for e in 0..NOMES.len() {
                let mut dst = vec![0u8; src.len()];
                aplicar(e, w, h, &src, &mut dst);
                assert!(dst.chunks(4).all(|p| p[3] == 255), "{e} {w}x{h}");
                if e == 0 {
                    assert_eq!(dst, src);
                }
            }
        }
        // cada página tem o Normal no meio e, juntas, mostram todos
        assert!(PAGINAS.iter().all(|p| p[4] == 0));
        let mut v: Vec<usize> = PAGINAS.concat();
        v.sort();
        v.dedup();
        assert_eq!(v, (0..NOMES.len()).collect::<Vec<_>>());
    }

    #[test]
    fn cor_e_distorcao() {
        let (w, h) = (8, 2);
        let src = quadro(w, h);
        let mut dst = vec![0u8; src.len()];
        aplicar(2, w, h, &src, &mut dst);
        assert!(dst.chunks(4).all(|p| p[0] == p[1] && p[1] == p[2]));
        aplicar(13, w, h, &src, &mut dst);
        for y in 0..h {
            for x in 0..w / 2 {
                let (a, b) = ((y * w + x) * 4, (y * w + w - 1 - x) * 4);
                assert_eq!(dst[a..a + 4], src[a..a + 4]);
                assert_eq!(dst[b..b + 4], src[a..a + 4]);
            }
        }
    }

    #[test]
    fn miniatura() {
        let src = quadro(4, 4);
        assert_eq!(reduzir(4, 4, &src, 4, 4), src);
        assert_eq!(reduzir(4, 4, &src, 2, 2)[4..8], src[8..12]);
    }
}
