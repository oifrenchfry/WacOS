//! O que os ajustes de reprodução fazem no som (PCM de 16 bits): velocidade sem mudar o tom, pular silêncios,
//! realçar (menos ruído, volume igualado) e substituir um trecho. Sem Windows aqui.

use crate::wav::Formato;

fn amostras(pcm: &[u8]) -> Vec<i16> {
    pcm.chunks_exact(2).map(|c| i16::from_le_bytes([c[0], c[1]])).collect()
}

fn bytes(v: &[i16]) -> Vec<u8> {
    v.iter().flat_map(|x| x.to_le_bytes()).collect()
}

/// (começo no original, começo no resultado, tamanho) em bytes, dos pedaços que ficaram
pub type Mapa = Vec<(usize, usize, usize)>;

/// tira as pausas longas (mais de meio segundo), deixando um respiro em cada ponta
pub fn sem_silencios(pcm: &[u8], f: Formato) -> (Vec<u8>, Mapa) {
    // blocos de 20 ms
    let passo = (f.taxa as usize / 50).max(1) * f.bloco();
    let niveis: Vec<f32> = pcm.chunks(passo).map(crate::wav::pico).collect();
    let maior = niveis.iter().cloned().fold(0.0f32, f32::max);
    let limiar = (maior * 0.04).max(0.004);
    let mut fica = vec![true; niveis.len()];
    let mut i = 0;
    while i < niveis.len() {
        if niveis[i] >= limiar {
            i += 1;
            continue;
        }
        let ini = i;
        while i < niveis.len() && niveis[i] < limiar {
            i += 1;
        }
        // 25 blocos = 0,5 s; 5 = 0,1 s de cada lado
        if i - ini > 25 {
            fica[ini + 5..i - 5].iter_mut().for_each(|x| *x = false);
        }
    }
    let mut out = Vec::with_capacity(pcm.len());
    let mut mapa: Mapa = Vec::new();
    for (k, pedaco) in pcm.chunks(passo).enumerate() {
        if !fica[k] {
            continue;
        }
        match mapa.last_mut() {
            Some((o, _, n)) if *o + *n == k * passo => *n += pedaco.len(),
            _ => mapa.push((k * passo, out.len(), pedaco.len())),
        }
        out.extend_from_slice(pedaco);
    }
    (out, mapa)
}

/// byte do resultado -> byte do original
pub fn para_original(mapa: &Mapa, b: usize) -> usize {
    match mapa.iter().rev().find(|(_, n, _)| *n <= b) {
        Some((o, n, t)) => o + (b - n).min(*t),
        None => b,
    }
}

/// byte do original -> byte do resultado (dentro de uma pausa cortada: o começo do pedaço seguinte)
pub fn do_original(mapa: &Mapa, b: usize) -> usize {
    for (o, n, t) in mapa {
        if b < o + t {
            return n + b.saturating_sub(*o);
        }
    }
    mapa.last().map(|(_, n, t)| n + t).unwrap_or(b)
}

/// muda a velocidade sem mudar o tom (WSOLA): janelas de 30 ms somadas pela metade, cada uma escolhida perto do
/// ponto certo, onde ela mais parece com a continuação da anterior
pub fn na_velocidade(pcm: &[u8], f: Formato, v: f32) -> Vec<u8> {
    let c = f.canais.max(1) as usize;
    let s = amostras(pcm);
    let n = s.len() / c;
    let salto = (f.taxa as usize * 15 / 1000).max(8);
    let janela = salto * 2;
    let busca = (f.taxa as usize / 100).max(4);
    if (v - 1.0).abs() < 0.01 || n < janela * 2 {
        return pcm.to_vec();
    }
    let saida_n = (n as f64 / v as f64) as usize;
    let mut soma = vec![0.0f32; (saida_n + janela) * c];
    let mono = |i: usize| s[i * c] as f32;
    let hann: Vec<f32> = (0..janela).map(|i| 0.5 - 0.5 * (std::f32::consts::TAU * i as f32 / janela as f32).cos()).collect();
    let mut anterior = 0usize;
    let mut k = 0usize;
    while k * salto < saida_n {
        let alvo = ((k * salto) as f64 * v as f64) as usize;
        let ini = if k == 0 {
            0
        } else {
            // o que viria naturalmente depois da janela anterior
            let esperado = anterior + salto;
            let (de, ate) = (alvo.saturating_sub(busca), (alvo + busca).min(n.saturating_sub(janela)));
            let mut melhor = (f32::MIN, alvo.min(n.saturating_sub(janela)));
            let mut p = de;
            while p <= ate && esperado + salto <= n {
                let mut q = 0.0f32;
                // uma amostra em cada 4 basta para comparar
                for i in (0..salto).step_by(4) {
                    q += mono(p + i) * mono(esperado + i);
                }
                if q > melhor.0 {
                    melhor = (q, p);
                }
                p += 2;
            }
            melhor.1
        };
        for i in 0..janela.min(n - ini) {
            // a primeira metade da primeira janela entra inteira
            let w = if k == 0 && i < salto { 1.0 } else { hann[i] };
            for j in 0..c {
                soma[(k * salto + i) * c + j] += s[(ini + i) * c + j] as f32 * w;
            }
        }
        anterior = ini;
        k += 1;
    }
    soma.truncate(saida_n * c);
    bytes(&soma.iter().map(|x| x.clamp(-32768.0, 32767.0) as i16).collect::<Vec<_>>())
}

/// "Realçar Gravação": corta o ronco grave, abaixa o ruído de fundo nas pausas e iguala o volume
pub fn realcar(pcm: &[u8], f: Formato) -> Vec<u8> {
    let c = f.canais.max(1) as usize;
    let s = amostras(pcm);
    let n = s.len() / c;
    if n == 0 {
        return pcm.to_vec();
    }
    // passa-altas de 90 Hz
    let a = 1.0 / (1.0 + std::f32::consts::TAU * 90.0 / f.taxa as f32);
    let mut v = vec![0.0f32; s.len()];
    for j in 0..c {
        let (mut x0, mut y0) = (s[j] as f32, 0.0f32);
        for i in 0..n {
            let x = s[i * c + j] as f32;
            y0 = a * (y0 + x - x0);
            x0 = x;
            v[i * c + j] = y0;
        }
    }
    // o ruído de fundo: o nível dos blocos mais quietos
    let passo = (f.taxa as usize / 100).max(1) * c;
    let rms: Vec<f32> = v.chunks(passo).map(|b| (b.iter().map(|x| x * x).sum::<f32>() / b.len() as f32).sqrt()).collect();
    let mut ordem = rms.clone();
    ordem.sort_by(|a, b| a.total_cmp(b));
    let piso = ordem[ordem.len() / 10];
    let topo = ordem[ordem.len() * 9 / 10];
    // sem diferença entre fala e fundo não há o que abaixar
    let limiar = if topo > piso * 3.0 { piso * 2.0 } else { 0.0 };
    let mut ganho = 1.0f32;
    for (k, bloco) in v.chunks_mut(passo).enumerate() {
        let alvo = if rms[k] < limiar { 0.2 } else { 1.0 };
        // abre rápido e fecha devagar, para não comer o começo das palavras
        let fim = ganho + (alvo - ganho) * if alvo > ganho { 0.9 } else { 0.25 };
        let m = bloco.len() as f32;
        for (i, x) in bloco.iter_mut().enumerate() {
            *x *= ganho + (fim - ganho) * i as f32 / m;
        }
        ganho = fim;
    }
    let pico = v.iter().fold(0.0f32, |m, x| m.max(x.abs()));
    // no máximo 8x: uma gravação quase muda não vira chiado alto
    let g = if pico > 1.0 { (29200.0 / pico).min(8.0) } else { 1.0 };
    bytes(&v.iter().map(|x| (x * g).clamp(-32768.0, 32767.0) as i16).collect::<Vec<_>>())
}

/// grava `novo` por cima de `original` a partir do byte `de`; o que sobrar depois continua
pub fn substituir(original: &[u8], novo: &[u8], de: usize) -> Vec<u8> {
    let de = de.min(original.len());
    let mut out = original[..de].to_vec();
    out.extend_from_slice(novo);
    if de + novo.len() < original.len() {
        out.extend_from_slice(&original[de + novo.len()..]);
    }
    out
}

#[cfg(test)]
mod testes {
    use super::*;

    const F: Formato = Formato { canais: 1, taxa: 8000 };

    fn tom(segundos: f32, hz: f32, amp: f32) -> Vec<u8> {
        bytes(&(0..(8000.0 * segundos) as usize).map(|i| (amp * (std::f32::consts::TAU * hz * i as f32 / 8000.0).sin()) as i16).collect::<Vec<_>>())
    }

    fn cruzamentos(pcm: &[u8]) -> usize {
        amostras(pcm).windows(2).filter(|w| w[0] < 0 && w[1] >= 0).count()
    }

    #[test]
    fn velocidade_muda_o_tempo_e_nao_o_tom() {
        let t = tom(2.0, 200.0, 10000.0);
        for v in [0.5, 1.5, 2.0] {
            let r = na_velocidade(&t, F, v);
            let s = F.segundos(r.len());
            assert!((s - 2.0 / v as f64).abs() < 0.01, "{v}: {s}");
            let hz = cruzamentos(&r) as f64 / s;
            assert!((hz - 200.0).abs() < 8.0, "{v}: {hz} Hz");
        }
        assert_eq!(na_velocidade(&t, F, 1.0), t);
    }

    #[test]
    fn silencios_saem_e_o_mapa_volta() {
        let mut t = tom(1.0, 200.0, 10000.0);
        t.extend(vec![0u8; 16000 * 3]);
        t.extend(tom(1.0, 200.0, 10000.0));
        let (r, mapa) = sem_silencios(&t, F);
        // 3 s de pausa viram 0,2 s
        assert!((F.segundos(r.len()) - 2.2).abs() < 0.05, "{}", F.segundos(r.len()));
        assert_eq!(mapa.len(), 2);
        assert_eq!(para_original(&mapa, 100), 100);
        let meio_do_segundo = 16000 * 4 + 8000;
        assert_eq!(para_original(&mapa, do_original(&mapa, meio_do_segundo)), meio_do_segundo);
        assert_eq!(do_original(&mapa, 16000 * 2), mapa[1].1);
        // sem pausas, nada muda
        let c = tom(1.0, 200.0, 10000.0);
        assert_eq!(sem_silencios(&c, F).0, c);
    }

    #[test]
    fn realcar_abaixa_o_fundo_e_sobe_a_fala() {
        let mut t = tom(1.0, 1000.0, 100.0);
        t.extend(tom(1.0, 300.0, 4000.0));
        t.extend(tom(1.0, 1000.0, 100.0));
        let r = realcar(&t, F);
        assert_eq!(r.len(), t.len());
        let pico = |a: usize, b: usize, v: &[u8]| crate::wav::pico(&v[a..b]);
        let (fala, fundo) = (pico(20000, 28000, &r), pico(36000, 46000, &r));
        assert!(fala > 0.8, "{fala}");
        assert!(fundo / fala < 100.0 / 4000.0 / 2.0, "{fundo} {fala}");
    }

    #[test]
    fn substituir_por_cima() {
        assert_eq!(substituir(b"abcdefgh", b"XY", 2), b"abXYefgh");
        assert_eq!(substituir(b"abcd", b"XYZW", 2), b"abXYZW");
        assert_eq!(substituir(b"ab", b"XY", 9), b"abXY");
    }
}
