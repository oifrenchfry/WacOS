//! Arquivos do Photoshop (.psd): a imagem pronta que o Photoshop grava junto das camadas (8 bits, RGB, cinza ou
//! CMYK, sem compressão ou RLE). O WIC não abre PSD.

use crate::imagem::Img;

pub fn ler(b: &[u8]) -> Option<Img> {
    if b.get(0..6)? != b"8BPS\0\x01" {
        return None;
    }
    let u16 = |i: usize| b.get(i..i + 2).map(|v| u16::from_be_bytes([v[0], v[1]]) as usize);
    let u32 = |i: usize| b.get(i..i + 4).map(|v| u32::from_be_bytes([v[0], v[1], v[2], v[3]]) as usize);
    let (canais, h, w, bits, modo) = (u16(12)?, u32(14)?, u32(18)?, u16(22)?, u16(24)?);
    if bits != 8 || w == 0 || h == 0 || canais == 0 || canais > 56 || w.checked_mul(h)? > 64 << 20 {
        return None;
    }
    let cores = match modo {
        1 => 1,
        3 => 3,
        4 => 4,
        _ => return None,
    };
    if canais < cores {
        return None;
    }
    // pula: dados de cor, recursos da imagem, camadas
    let mut i: usize = 26;
    for _ in 0..3 {
        i = i.checked_add(4 + u32(i)?)?;
    }
    let compressao = u16(i)?;
    i += 2;
    // o primeiro canal depois das cores é a transparência
    let usar = canais.min(cores + 1);
    let n = w * h;
    let mut planos = vec![0u8; usar * n];
    match compressao {
        0 => {
            for c in 0..usar {
                planos[c * n..(c + 1) * n].copy_from_slice(b.get(i + c * n..i + (c + 1) * n)?);
            }
        }
        1 => {
            let tabela = i;
            let mut p = i + canais * h * 2;
            for c in 0..usar {
                for y in 0..h {
                    let tam = u16(tabela + (c * h + y) * 2)?;
                    let linha = b.get(p..p + tam)?;
                    p += tam;
                    let o = &mut planos[c * n + y * w..c * n + (y + 1) * w];
                    let (mut r, mut x) = (0, 0);
                    // PackBits
                    while r < linha.len() && x < w {
                        let k = linha[r] as i8 as i32;
                        r += 1;
                        if k >= 0 {
                            let q = (k as usize + 1).min(w - x);
                            o[x..x + q].copy_from_slice(linha.get(r..r + q)?);
                            r += k as usize + 1;
                            x += q;
                        } else if k != -128 {
                            let q = ((1 - k) as usize).min(w - x);
                            o[x..x + q].fill(*linha.get(r)?);
                            r += 1;
                            x += q;
                        }
                    }
                }
            }
        }
        _ => return None,
    }
    let mut img = Img::nova(w as u32, h as u32);
    for k in 0..n {
        let v = |c: usize| planos[c * n + k] as u32;
        let (r, g, bl) = match modo {
            1 => (v(0), v(0), v(0)),
            3 => (v(0), v(1), v(2)),
            // o PSD guarda CMYK invertido (255 = sem tinta)
            _ => (v(0) * v(3) / 255, v(1) * v(3) / 255, v(2) * v(3) / 255),
        };
        let a = if usar > cores { v(cores) } else { 255 };
        img.px[k * 4..k * 4 + 4].copy_from_slice(&[(bl * a / 255) as u8, (g * a / 255) as u8, (r * a / 255) as u8, a as u8]);
    }
    Some(img)
}

#[cfg(test)]
mod testes {
    use super::*;

    fn cabecalho(canais: u16, w: u32, h: u32) -> Vec<u8> {
        let mut b = b"8BPS\0\x01\0\0\0\0\0\0".to_vec();
        b.extend(canais.to_be_bytes());
        b.extend(h.to_be_bytes());
        b.extend(w.to_be_bytes());
        b.extend(8u16.to_be_bytes());
        b.extend(3u16.to_be_bytes());
        for _ in 0..3 {
            b.extend(0u32.to_be_bytes());
        }
        b
    }

    #[test]
    fn cru_e_rle() {
        let mut b = cabecalho(3, 2, 1);
        b.extend(0u16.to_be_bytes());
        b.extend([255, 0, 0, 255, 0, 0]);
        let i = ler(&b).unwrap();
        assert_eq!(i.px, [0, 0, 255, 255, 0, 255, 0, 255]);

        let mut b = cabecalho(3, 4, 1);
        b.extend(1u16.to_be_bytes());
        for _ in 0..3 {
            b.extend(2u16.to_be_bytes());
        }
        for c in [10u8, 20, 30] {
            b.extend([(-3i8) as u8, c]); // 4 vezes
        }
        let i = ler(&b).unwrap();
        assert_eq!(&i.px[12..16], &[30, 20, 10, 255]);
        assert!(ler(&b[..30]).is_none());
    }
}
