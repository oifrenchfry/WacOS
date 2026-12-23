//! A soma do som das fontes (computador e microfone) no relógio do vídeo: cada pacote entra na posição do seu
//! instante, o que falta é silêncio. 48 kHz, estéreo, 16 bits.

use std::collections::VecDeque;

pub const TAXA: u32 = 48_000;
/// um pacote que diz estar mais longe que isto do que já saiu é um relógio estragado
const LONGE: i64 = 10 * TAXA as i64;

#[derive(Default)]
pub struct Mistura {
    /// o próximo quadro a sair
    proximo: i64,
    /// amostras intercaladas a partir de `proximo`
    pendente: VecDeque<i32>,
}

impl Mistura {
    pub fn proximo(&self) -> i64 {
        self.proximo
    }
    /// soma `amostras` (estéreo intercalado) a partir do quadro `em`; o que já passou é jogado fora
    pub fn somar(&mut self, em: i64, amostras: &[i16]) {
        if em - self.proximo > LONGE {
            return;
        }
        let pular = (self.proximo - em).max(0) as usize * 2;
        if pular >= amostras.len() {
            return;
        }
        let ini = (em - self.proximo).max(0) as usize * 2;
        let resto = &amostras[pular..];
        if self.pendente.len() < ini + resto.len() {
            self.pendente.resize(ini + resto.len(), 0);
        }
        for (i, &a) in resto.iter().enumerate() {
            self.pendente[ini + i] += a as i32;
        }
    }
    /// os quadros de `proximo` até `ate`
    pub fn tirar(&mut self, ate: i64) -> Vec<i16> {
        let n = (ate - self.proximo).max(0) as usize;
        let v = (0..n * 2).map(|_| self.pendente.pop_front().unwrap_or(0).clamp(i16::MIN as i32, i16::MAX as i32) as i16).collect();
        self.proximo += n as i64;
        v
    }
}

/// o quadro de um instante, contado do começo do vídeo (os dois em unidades de 100 ns)
pub fn quadro_de(t: i64) -> i64 {
    t * TAXA as i64 / 10_000_000
}

/// onde um pacote entra: no seu instante, ou colado no anterior da mesma fonte se a diferença for só tremor (20 ms)
pub fn posicao(pelo_relogio: i64, fim_anterior: Option<i64>) -> i64 {
    match fim_anterior {
        Some(f) if (pelo_relogio - f).abs() < TAXA as i64 / 50 => f,
        _ => pelo_relogio,
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn soma_no_lugar_certo() {
        let mut m = Mistura::default();
        m.somar(1, &[10, -10, 20, -20]);
        m.somar(2, &[5, 5]);
        assert_eq!(m.tirar(4), [0, 0, 10, -10, 25, -15, 0, 0]);
        assert_eq!(m.proximo(), 4);
    }

    #[test]
    fn atrasado_estourado_e_perdido() {
        let mut m = Mistura::default();
        m.tirar(10);
        // metade do pacote já passou
        m.somar(9, &[1, 1, 2, 2]);
        m.somar(-500, &[9, 9]);
        m.somar(10 + LONGE + 1, &[9, 9]);
        m.somar(11, &[30000, -30000]);
        m.somar(11, &[30000, -30000]);
        assert_eq!(m.tirar(12), [2, 2, i16::MAX, i16::MIN]);
        assert!(m.tirar(5).is_empty());
    }

    #[test]
    fn tremor_nao_abre_buraco() {
        assert_eq!(posicao(1000, None), 1000);
        assert_eq!(posicao(1003, Some(1000)), 1000);
        assert_eq!(posicao(5000, Some(1000)), 5000);
        assert_eq!(quadro_de(10_000_000), 48_000);
        assert_eq!(quadro_de(-10_000_000), -48_000);
    }
}
