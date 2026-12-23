use crate::dados::*;
use crate::guardados::*;

const FEED: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<rss version="2.0" xmlns:itunes="http://www.itunes.com/dtds/podcast-1.0.dtd">
<channel>
  <title>Programa &amp; Teste</title>
  <itunes:author>Autora</itunes:author>
  <description><![CDATA[<p>Um <b>teste</b>&nbsp;de feed.</p><p>Segunda linha</p>]]></description>
  <itunes:image href="https://exemplo.com/capa.jpg"/>
  <item>
    <title>Dois</title>
    <pubDate>Tue, 22 Dec 2026 08:00:00 -0300</pubDate>
    <itunes:duration>1:02:03</itunes:duration>
    <enclosure url="https://exemplo.com/2.mp3" type="audio/mpeg" length="1"/>
  </item>
  <item><title>Sem áudio</title></item>
  <item><title>Do disco</title><enclosure url="file:///C:/x.mp3"/></item>
  <item>
    <title>Um</title>
    <enclosure url="http://exemplo.com/1.mp3"/>
    <itunes:duration>600</itunes:duration>
  </item>
</channel>
</rss>"#;

#[test]
fn le_o_feed() {
    let (p, d, e) = feed(FEED, 100).unwrap();
    assert_eq!((p.titulo.as_str(), p.autor.as_str(), p.capa.as_str()), ("Programa & Teste", "Autora", "https://exemplo.com/capa.jpg"));
    assert_eq!(d, "Um teste de feed.\nSegunda linha");
    assert_eq!(e.iter().map(|e| e.titulo.as_str()).collect::<Vec<_>>(), ["Dois", "Um"]);
    assert_eq!((e[0].duracao, e[0].data), (3723, 1_797_937_200));
    assert_eq!(e[1].duracao, 600);
    assert_eq!(feed(FEED, 1).unwrap().2.len(), 1);
    assert!(feed("<html>404</html>", 10).is_none());
    assert!(feed("isto não é XML", 10).is_none());
}

#[test]
fn datas_e_tempos() {
    assert_eq!(data_rfc822("Thu, 01 Jan 1970 00:00:00 GMT"), Some(0));
    assert_eq!(data_rfc822("1 Mar 2024 12:00:00 +0100"), Some(1_709_290_800));
    assert_eq!(data_rfc822("ontem"), None);
    assert_eq!((duracao("59:10"), duracao(""), duracao("abc"), duracao("-5")), (3550, 0, 0, 0));
    assert_eq!((tempo_curto(3723), tempo_curto(20), relogio(3723.0), relogio(65.0)), ("1 h 2 min".into(), "1 min".into(), "1:02:03".into(), "1:05".into()));
    assert_eq!(sem_html("a &#233; &#x41; &foo; < b"), "a é A &foo; < b");
}

#[test]
fn respostas_do_diretorio() {
    let b = r#"{"resultCount":2,"results":[{"collectionId":7,"collectionName":"Um","artistName":"A","feedUrl":"https://f/1","artworkUrl600":"https://i/600.jpg"},{"collectionName":"Sem feed"}]}"#;
    let v = busca(b);
    assert_eq!(v.len(), 1);
    assert_eq!((v[0].id, v[0].capa.as_str()), (7, "https://i/600.jpg"));
    let t = r#"{"feed":{"results":[{"id":"42","name":"Topo","artistName":"B","artworkUrl100":"https://i/100x100bb.png"}]}}"#;
    let v = paradas(t);
    assert_eq!((v[0].id, v[0].capa.as_str(), v[0].feed.as_str()), (42, "https://i/300x300bb.png", ""));
    assert!(busca("oops").is_empty() && paradas("{}").is_empty());
}

#[test]
fn guarda_o_que_se_segue() {
    let mut g = Guardados::default();
    let p = Programa { id: 0, titulo: "T".into(), autor: "A".into(), capa: "c".into(), feed: "f".into() };
    g.alternar(&p);
    assert!(g.segue("f"));
    g.marcar("u1", 10, false);
    g.marcar("u2", 0, true);
    g.marcar("u1", 20, false);
    g.ultimo = Some(Ultimo { url: "u1".into(), titulo: "E".into(), programa: "T".into(), capa: "c".into() });
    let linhas = g.escrever(str::to_string);
    let lido = Guardados::ler(&linhas, |l| l.split('\t').map(str::to_string).collect());
    assert_eq!(lido, g);
    assert_eq!(lido.posicoes.len(), 2);
    assert_eq!(lido.posicao("u1").unwrap().segundos, 20);
    g.alternar(&p);
    assert!(!g.segue("f"));
}
