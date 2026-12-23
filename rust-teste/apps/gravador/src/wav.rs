//! O WAV das gravações (PCM de 16 bits). Sem Windows aqui.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Formato {
    pub canais: u16,
    pub taxa: u32,
}

impl Formato {
    pub const GRAVACAO: Formato = Formato { canais: 1, taxa: 44100 };
    /// bytes de um instante (todos os canais)
    pub fn bloco(&self) -> usize {
        self.canais as usize * 2
    }
    pub fn por_segundo(&self) -> usize {
        self.taxa as usize * self.bloco()
    }
    pub fn segundos(&self, bytes: usize) -> f64 {
        bytes as f64 / self.por_segundo().max(1) as f64
    }
    /// o byte do instante `s`, alinhado ao bloco
    pub fn byte(&self, s: f64) -> usize {
        (s.max(0.0) * self.taxa as f64) as usize * self.bloco()
    }
}

pub const CABECALHO: usize = 44;

pub fn cabecalho(f: Formato, dados: usize) -> [u8; CABECALHO] {
    let dados = dados.min(u32::MAX as usize - CABECALHO) as u32;
    let mut c = [0u8; CABECALHO];
    c[0..4].copy_from_slice(b"RIFF");
    c[4..8].copy_from_slice(&(dados + 36).to_le_bytes());
    c[8..16].copy_from_slice(b"WAVEfmt ");
    c[16..20].copy_from_slice(&16u32.to_le_bytes());
    c[20..22].copy_from_slice(&1u16.to_le_bytes());
    c[22..24].copy_from_slice(&f.canais.to_le_bytes());
    c[24..28].copy_from_slice(&f.taxa.to_le_bytes());
    c[28..32].copy_from_slice(&(f.por_segundo() as u32).to_le_bytes());
    c[32..34].copy_from_slice(&(f.bloco() as u16).to_le_bytes());
    c[34..36].copy_from_slice(&16u16.to_le_bytes());
    c[36..40].copy_from_slice(b"data");
    c[40..44].copy_from_slice(&dados.to_le_bytes());
    c
}

/// (formato, começo dos dados, tamanho dos dados). `tamanho_arquivo` limita um "data" mentiroso; `b` precisa ter só o
/// começo do arquivo (os pedaços antes do "data")
pub fn ler(b: &[u8], tamanho_arquivo: usize) -> Option<(Formato, usize, usize)> {
    if b.len() < 12 || &b[0..4] != b"RIFF" || &b[8..12] != b"WAVE" {
        return None;
    }
    let u16_ = |i: usize| b.get(i..i + 2).map(|x| u16::from_le_bytes([x[0], x[1]]));
    let u32_ = |i: usize| b.get(i..i + 4).map(|x| u32::from_le_bytes([x[0], x[1], x[2], x[3]]));
    let mut i = 12;
    let mut formato = None;
    loop {
        let id = b.get(i..i + 4)?;
        let n = u32_(i + 4)? as usize;
        match id {
            b"fmt " => {
                let (tipo, canais, taxa, bits) = (u16_(i + 8)?, u16_(i + 10)?, u32_(i + 12)?, u16_(i + 22)?);
                if (tipo != 1 && tipo != 0xFFFE) || bits != 16 || !(1..=2).contains(&canais) || !(4000..=384_000).contains(&taxa) {
                    return None;
                }
                formato = Some(Formato { canais, taxa });
            }
            b"data" => {
                let f = formato?;
                let inicio = i + 8;
                let n = n.min(tamanho_arquivo.saturating_sub(inicio));
                return Some((f, inicio, n - n % f.bloco()));
            }
            _ => {}
        }
        i = i.checked_add(8 + n + (n & 1))?;
    }
}

/// o maior valor (0..1) de cada pedaço de `pcm` partido em `n`
pub fn picos(pcm: &[u8], n: usize) -> Vec<f32> {
    let amostras = pcm.len() / 2;
    if amostras == 0 || n == 0 {
        return Vec::new();
    }
    let n = n.min(amostras);
    (0..n)
        .map(|i| {
            let (a, b) = (i * amostras / n, (i + 1) * amostras / n);
            pico(&pcm[a * 2..b * 2])
        })
        .collect()
}

pub fn pico(pcm: &[u8]) -> f32 {
    pcm.chunks_exact(2).map(|c| i16::from_le_bytes([c[0], c[1]]).unsigned_abs()).max().unwrap_or(0) as f32 / 32768.0
}

/// "3:07", "1:02:09"
pub fn duracao(s: f64) -> String {
    let t = s.max(0.0) as u64;
    if t >= 3600 {
        format!("{}:{:02}:{:02}", t / 3600, t / 60 % 60, t % 60)
    } else {
        format!("{}:{:02}", t / 60, t % 60)
    }
}

/// um nome que o Windows aceita como arquivo (vazio: não dá)
pub fn nome_de_arquivo(s: &str) -> String {
    let limpo: String = s.chars().map(|c| if (c as u32) < 32 || "\\/:*?\"<>|".contains(c) { ' ' } else { c }).take(80).collect();
    let limpo = limpo.trim().trim_end_matches(['.', ' ']).to_string();
    let base = limpo.split('.').next().unwrap_or("").trim().to_ascii_uppercase();
    let reservado = matches!(base.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || (base.len() == 4 && (base.starts_with("COM") || base.starts_with("LPT")) && base.ends_with(|c: char| c.is_ascii_digit()));
    if reservado {
        String::new()
    } else {
        limpo
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn cabecalho_vai_e_volta() {
        let f = Formato::GRAVACAO;
        let mut b = cabecalho(f, 1000).to_vec();
        b.resize(CABECALHO + 1000, 0);
        assert_eq!(ler(&b, b.len()), Some((f, 44, 1000)));
        // arquivo cortado no meio (queda de energia): só o que existe
        assert_eq!(ler(&b, 144), Some((f, 44, 100)));
        assert!(ler(b"RIFF....WAVEdata\x04\0\0\0abcd", 24).is_none());
        assert!(ler(b"nada", 4).is_none());
    }

    #[test]
    fn picos_e_tempos() {
        let pcm: Vec<u8> = [0i16, 16384, -32768, 0].iter().flat_map(|v| v.to_le_bytes()).collect();
        assert_eq!(picos(&pcm, 2), vec![0.5, 1.0]);
        assert!(picos(&[], 5).is_empty());
        assert_eq!(duracao(187.9), "3:07");
        assert_eq!(duracao(3729.0), "1:02:09");
        assert_eq!(Formato::GRAVACAO.byte(1.0), 88200);
    }

    #[test]
    fn nomes() {
        assert_eq!(nome_de_arquivo(" a/b: c. "), "a b  c");
        assert_eq!(nome_de_arquivo("CON"), "");
        assert_eq!(nome_de_arquivo("com1.x"), "");
        assert_eq!(nome_de_arquivo("../.."), "");
    }
}
