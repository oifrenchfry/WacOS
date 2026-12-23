//! As contas do mapa (mapa.rs): a projeção Web Mercator dos mapas em quadrados de 256, os quadrados que cobrem a
//! janela e o agrupamento das fotos próximas. Sem nada do Windows.

pub const LADO: f64 = 256.0;
pub const ZOOM_MIN: u32 = 2;
pub const ZOOM_MAX: u32 = 18;
/// a latitude onde o mapa quadrado acaba
const LAT_MAX: f64 = 85.05112878;

/// o ponto no mapa inteiro, de 0 a 1 nos dois eixos
pub fn projetar(lat: f64, lon: f64) -> (f64, f64) {
    let lat = lat.clamp(-LAT_MAX, LAT_MAX).to_radians();
    ((lon + 180.0) / 360.0, (1.0 - (lat.tan() + 1.0 / lat.cos()).ln() / std::f64::consts::PI) / 2.0)
}

/// o tamanho do mapa inteiro no zoom `z`
pub fn mundo(z: u32) -> f64 {
    LADO * (1u64 << z) as f64
}

/// o que se vê: o centro (0 a 1) e o zoom
#[derive(Clone, Copy, Debug)]
pub struct Vista {
    pub cx: f64,
    pub cy: f64,
    pub z: u32,
}

impl Vista {
    /// onde um ponto do mapa cai numa janela de w x h
    pub fn na_tela(&self, (x, y): (f64, f64), w: f64, h: f64) -> (f64, f64) {
        ((x - self.cx) * mundo(self.z) + w / 2.0, (y - self.cy) * mundo(self.z) + h / 2.0)
    }
    /// arrastar o mapa em (dx, dy) pontos
    pub fn arrastar(&mut self, dx: f64, dy: f64) {
        self.cx = (self.cx - dx / mundo(self.z)).clamp(0.0, 1.0);
        self.cy = (self.cy - dy / mundo(self.z)).clamp(0.0, 1.0);
    }
    /// muda o zoom deixando o ponto (px, py) da janela no mesmo lugar do mapa
    pub fn zoom(&mut self, passo: i32, px: f64, py: f64, w: f64, h: f64) {
        let z = (self.z as i32 + passo).clamp(ZOOM_MIN as i32, ZOOM_MAX as i32) as u32;
        let (dx, dy) = (px - w / 2.0, py - h / 2.0);
        let x = self.cx + dx / mundo(self.z);
        let y = self.cy + dy / mundo(self.z);
        self.z = z;
        self.cx = (x - dx / mundo(z)).clamp(0.0, 1.0);
        self.cy = (y - dy / mundo(z)).clamp(0.0, 1.0);
    }
    /// os quadrados que cobrem a janela: (coluna, linha, x e y na tela)
    pub fn quadrados(&self, w: f64, h: f64) -> Vec<(u32, u32, f64, f64)> {
        let n = 1i64 << self.z;
        let (esq, topo) = (self.cx * mundo(self.z) - w / 2.0, self.cy * mundo(self.z) - h / 2.0);
        let faixa = |ini: f64, tam: f64| ((ini / LADO).floor() as i64).max(0)..(((ini + tam) / LADO).ceil() as i64).min(n);
        let mut v = Vec::new();
        for lin in faixa(topo, h) {
            for col in faixa(esq, w) {
                v.push((col as u32, lin as u32, (col as f64 * LADO - esq).round(), (lin as f64 * LADO - topo).round()));
            }
        }
        v
    }
    /// a vista que mostra todos os pontos, com `margem` em volta
    pub fn enquadrar(pontos: &[(f64, f64)], w: f64, h: f64, margem: f64, zoom_max: u32) -> Vista {
        if pontos.is_empty() {
            return Vista { cx: 0.5, cy: 0.4, z: ZOOM_MIN };
        }
        let (mut x0, mut y0, mut x1, mut y1) = (1.0f64, 1.0f64, 0.0f64, 0.0f64);
        for &(x, y) in pontos {
            (x0, y0, x1, y1) = (x0.min(x), y0.min(y), x1.max(x), y1.max(y));
        }
        let (lw, lh) = ((w - 2.0 * margem).max(64.0), (h - 2.0 * margem).max(64.0));
        let z = (ZOOM_MIN..=zoom_max).rev().find(|&z| (x1 - x0) * mundo(z) <= lw && (y1 - y0) * mundo(z) <= lh).unwrap_or(ZOOM_MIN);
        Vista { cx: (x0 + x1) / 2.0, cy: (y0 + y1) / 2.0, z }
    }
}

pub struct Grupo {
    /// o centro, no mapa (0 a 1)
    pub x: f64,
    pub y: f64,
    /// posições em `pontos`
    pub itens: Vec<usize>,
}

/// junta os pontos a menos de `raio` pontos de tela uns dos outros, no zoom `z`
pub fn agrupar(pontos: &[(f64, f64)], z: u32, raio: f64) -> Vec<Grupo> {
    let r = raio / mundo(z);
    let mut grupos: Vec<Grupo> = Vec::new();
    for (i, &(x, y)) in pontos.iter().enumerate() {
        match grupos.iter_mut().find(|g| (g.x - x).abs() < r && (g.y - y).abs() < r) {
            Some(g) => {
                let n = g.itens.len() as f64;
                g.x = (g.x * n + x) / (n + 1.0);
                g.y = (g.y * n + y) / (n + 1.0);
                g.itens.push(i);
            }
            None => grupos.push(Grupo { x, y, itens: vec![i] }),
        }
    }
    grupos
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn projecao() {
        assert_eq!(projetar(0.0, 0.0), (0.5, 0.5));
        let (x, y) = projetar(85.05112878, -180.0);
        assert!(x.abs() < 1e-9 && y.abs() < 1e-6);
        // Greenwich no zoom 12: coluna 2048, linha 1362
        let (x, y) = projetar(51.4779, 0.0);
        assert_eq!(((x * 4096.0) as u32, (y * 4096.0) as u32), (2048, 1362));
    }

    #[test]
    fn zoom_segura_o_ponto_e_quadrados_cobrem() {
        let mut v = Vista { cx: 0.5, cy: 0.5, z: 4 };
        let antes = (v.cx + 100.0 / mundo(v.z), v.cy + 50.0 / mundo(v.z));
        v.zoom(1, 500.0, 350.0, 800.0, 600.0);
        let p = v.na_tela(antes, 800.0, 600.0);
        assert!((p.0 - 500.0).abs() < 1e-6 && (p.1 - 350.0).abs() < 1e-6);
        let q = v.quadrados(800.0, 600.0);
        assert!(q.iter().all(|&(c, l, x, y)| c < 32 && l < 32 && x > -256.0 && x < 800.0 && y > -256.0 && y < 600.0));
        assert!(q.len() >= 12);
        // no zoom mínimo o mundo todo cabe e nada fora dele é pedido
        assert_eq!(Vista { cx: 0.5, cy: 0.5, z: 2 }.quadrados(3000.0, 3000.0).len(), 16);
    }

    #[test]
    fn enquadrar_e_agrupar() {
        let p = [projetar(-23.55, -46.63), projetar(-23.56, -46.64), projetar(-22.90, -43.17)];
        let v = Vista::enquadrar(&p, 800.0, 600.0, 60.0, 15);
        for q in p {
            let (x, y) = v.na_tela(q, 800.0, 600.0);
            assert!((0.0..800.0).contains(&x) && (0.0..600.0).contains(&y));
        }
        assert_eq!(Vista::enquadrar(&p[..1], 800.0, 600.0, 60.0, 15).z, 15);
        let g = agrupar(&p, v.z, 60.0);
        assert_eq!(g.len(), 2);
        assert_eq!(g[0].itens, [0, 1]);
        assert_eq!(agrupar(&p, 16, 60.0).len(), 3);
    }
}
