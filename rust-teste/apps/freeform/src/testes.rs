use crate::quadro::*;

fn nota(x: f32) -> Item {
    Item::Nota { x, y: 0.0, l: 100.0, a: 50.0, cor: 1, texto: "oi".into() }
}

#[test]
fn toca_move_e_redimensiona() {
    let traco = Item::Traco { pontos: vec![(0.0, 0.0), (100.0, 0.0)], cor: 0, largura: 4.0, marcador: false };
    assert!(traco.toca((50.0, 5.0), 4.0) && !traco.toca((50.0, 9.0), 4.0));
    let seta = Item::Forma { forma: Forma::Seta, x: 100.0, y: 100.0, l: -100.0, a: -100.0, cor: 0, texto: String::new() };
    assert_eq!(seta.caixa(), (0.0, 0.0, 100.0, 100.0));
    assert!(seta.toca((50.0, 52.0), 4.0) && !seta.toca((90.0, 10.0), 4.0));
    let q = Quadro { titulo: "q".into(), itens: vec![nota(0.0), nota(50.0)], alterado: 0 };
    assert_eq!(q.sob((60.0, 10.0), 2.0), Some(1));
    assert_eq!(q.sob((10.0, 10.0), 2.0), Some(0));
    assert_eq!(q.sob((500.0, 10.0), 2.0), None);
    assert_eq!(q.caixa(), Some((0.0, 0.0, 150.0, 50.0)));
    let mut n = nota(0.0);
    n.mover(10.0, 20.0);
    n.redimensionar((0.0, 200.0));
    assert_eq!(n.caixa(), (10.0, 20.0, 10.0 + MINIMO, 200.0));
    let mut i = Item::Imagem { x: 0.0, y: 0.0, l: 200.0, a: 100.0, arquivo: "a.png".into() };
    i.redimensionar((400.0, 0.0));
    assert_eq!(i.caixa(), (0.0, 0.0, 400.0, 200.0));
    let mut t = traco.clone();
    t.redimensionar((202.0, 50.0));
    assert_eq!(t.caixa(), (-2.0, -2.0, 202.0, 2.0));
}

#[test]
fn desfaz_e_refaz() {
    let mut itens = vec![nota(0.0)];
    let mut h = Historia::default();
    h.guardar(&itens);
    itens.push(nota(1.0));
    h.guardar(&itens);
    h.guardar(&itens); // nada mudou
    assert!(h.desfazer(&mut itens));
    assert_eq!(itens.len(), 1);
    assert!(h.refazer(&mut itens));
    assert_eq!(itens.len(), 2);
    assert!(!h.refazer(&mut itens));
}

#[test]
fn clicar_nao_apaga_o_refazer_mas_mudar_apaga() {
    let mut itens = vec![nota(0.0)];
    let mut h = Historia::default();
    h.guardar(&itens);
    itens.push(nota(1.0));
    assert!(h.desfazer(&mut itens));
    h.guardar(&itens); // clicou num item sem mover
    assert!(h.refazer(&mut itens));
    assert_eq!(itens.len(), 2);

    assert!(h.desfazer(&mut itens));
    h.guardar(&itens);
    itens.push(nota(2.0));
    assert!(!h.refazer(&mut itens));
    assert_eq!(itens, [nota(0.0), nota(2.0)]);

    // desfazer a mudança nova não traz de volta um refazer antigo
    assert!(h.desfazer(&mut itens));
    assert!(h.refazer(&mut itens));
    assert_eq!(itens, [nota(0.0), nota(2.0)]);
    assert!(!h.refazer(&mut itens));
}

#[test]
fn grava_e_le() {
    let q = Quadro {
        titulo: "Ideias".into(),
        itens: vec![nota(1.0), Item::Traco { pontos: vec![(1.0, 2.0)], cor: 3, largura: 2.0, marcador: true }, Item::Forma { forma: Forma::Elipse, x: 0.0, y: 0.0, l: 5.0, a: 5.0, cor: 2, texto: "x".into() }],
        alterado: 7,
    };
    assert_eq!(Quadro::ler(&q.escrever()), Some(q));
    assert_eq!(Quadro::ler("{"), None);
    let mut p = vec![(0.0, 0.0)];
    junta_ponto(&mut p, (0.5, 0.0), 1.0);
    junta_ponto(&mut p, (2.0, 0.0), 1.0);
    assert_eq!(p, [(0.0, 0.0), (2.0, 0.0)]);
}
