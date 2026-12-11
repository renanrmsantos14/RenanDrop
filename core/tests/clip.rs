//! Área de transferência de ponta a ponta: motores reais em loopback, perfis e portas separados.

use renandrop_core::clip::{self, Clip, LocalCopy, Payload};
use renandrop_core::crypto::Identity;
use renandrop_core::session::{
    client_handshake, read_preamble, recv_msg, send_msg, server_handshake, Msg,
};
use renandrop_core::{Engine, EngineOptions, Event};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicU16, AtomicUsize, Ordering::SeqCst};
use std::sync::mpsc::Receiver;
use std::sync::Arc;
use std::time::{Duration, Instant};

struct Node {
    name: String,
    eng: Engine,
    rx: Receiver<Event>,
    clip: Option<(Clip, Receiver<clip::Event>)>,
    tmp: tempfile::TempDir,
}

fn next_port() -> u16 {
    static NEXT: AtomicU16 = AtomicU16::new(0);
    loop {
        let p = 20_000 + (std::process::id() % 1_000) as u16 * 10 + NEXT.fetch_add(1, SeqCst);
        if TcpListener::bind(("0.0.0.0", p)).is_ok() {
            return p;
        }
    }
}

fn start(dir: &std::path::Path, name: &str) -> (Engine, Receiver<Event>) {
    Engine::start(EngineOptions {
        profile: dir.join("perfil"),
        port: Some(next_port()),
        name: Some(name.into()),
        recv_dir: Some(dir.join("recebidos")),
        discovery: false,
    })
    .unwrap()
}

/// Aparelho sem a área de transferência: igual a uma versão antiga.
fn old_node(name: &str) -> Node {
    let tmp = tempfile::tempdir().unwrap();
    let (eng, rx) = start(tmp.path(), name);
    Node {
        name: name.into(),
        eng,
        rx,
        clip: None,
        tmp,
    }
}

fn node(name: &str) -> Node {
    let mut n = old_node(name);
    n.open();
    n
}

impl Node {
    fn open(&mut self) {
        self.clip = Some(self.eng.open_clip(false).unwrap());
    }
    fn clip(&self) -> &Clip {
        &self.clip.as_ref().unwrap().0
    }
    fn id(&self) -> String {
        self.eng.id()
    }
    fn addr(&self) -> SocketAddr {
        SocketAddr::from(([127, 0, 0, 1], self.eng.port()))
    }
    fn dir(&self) -> std::path::PathBuf {
        self.tmp.path().join("perfil")
    }
    fn stop(&self) {
        self.eng.shutdown();
        // Os canais caem na hora; dá um instante às threads antes de mexer nos arquivos.
        std::thread::sleep(Duration::from_millis(300));
    }
    /// Sobe de novo com o mesmo perfil, em outra porta.
    fn restart(&mut self) {
        (self.eng, self.rx) = start(self.tmp.path(), &self.name);
        self.open();
    }
    fn copy(&self, t: &str) {
        assert!(
            self.clip().local_copy(LocalCopy::text(t)).is_some(),
            "{}: cópia ignorada: {t}",
            self.name
        );
    }
    fn has(&self, t: &str) -> bool {
        self.clip()
            .history("", None, 500)
            .unwrap()
            .iter()
            .any(|i| i.text.as_deref() == Some(t))
    }
    fn gets(&self, t: &str) {
        until(&format!("{} receber {t:?}", self.name), || self.has(t));
    }
    fn connected(&self, other: &Node) -> bool {
        self.clip()
            .devices()
            .iter()
            .any(|d| d.id == other.id() && d.connected)
    }
    fn on(&self, other: &Node, on: bool) {
        self.clip().set_device(&other.id(), on).unwrap();
    }
    /// Próximo conteúdo a aplicar na área de transferência do sistema.
    fn applied(&self) -> (String, Payload) {
        let rx = &self.clip.as_ref().unwrap().1;
        let end = Instant::now() + Duration::from_secs(30);
        loop {
            match rx.recv_timeout(end.saturating_duration_since(Instant::now())) {
                Ok(clip::Event::Apply { id, payload }) => return (id, payload),
                Ok(_) => {}
                Err(_) => panic!("{}: nada foi aplicado", self.name),
            }
        }
    }
    fn nothing_applied(&self) {
        let rx = &self.clip.as_ref().unwrap().1;
        while let Ok(e) = rx.try_recv() {
            assert!(
                !matches!(e, clip::Event::Apply { .. }),
                "{}: aplicou {e:?}",
                self.name
            );
        }
    }
}

impl Drop for Node {
    fn drop(&mut self) {
        self.eng.shutdown();
    }
}

fn until(what: &str, f: impl Fn() -> bool) {
    let end = Instant::now() + Duration::from_secs(30);
    while !f() {
        assert!(Instant::now() < end, "tempo esgotado: {what}");
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// Tempo em que um vazamento apareceria: os motores tentam ligar a cada 2 s.
fn settle() {
    std::thread::sleep(Duration::from_millis(3500));
}

fn wait<T>(rx: &Receiver<Event>, mut f: impl FnMut(&Event) -> Option<T>) -> T {
    let end = Instant::now() + Duration::from_secs(30);
    loop {
        match rx.recv_timeout(end.saturating_duration_since(Instant::now())) {
            Ok(ev) => {
                if let Some(v) = f(&ev) {
                    return v;
                }
            }
            Err(_) => panic!("tempo esgotado esperando evento"),
        }
    }
}

fn pair(a: &Node, b: &Node) {
    pair_with(a, b, true);
}

/// `clip_a`: o lado A liga a área de transferência no pareamento (o B sempre liga).
fn pair_with(a: &Node, b: &Node, clip_a: bool) {
    a.eng.pair_addr(vec![b.addr()]).unwrap();
    let pick = |e: &Event| match e {
        Event::PairPrompt { req_id, .. } => Some(req_id.clone()),
        _ => None,
    };
    let (ra, rb) = (wait(&a.rx, pick), wait(&b.rx, pick));
    a.eng.confirm_pair(&ra, true, clip_a);
    b.eng.confirm_pair(&rb, true, true);
    for n in [a, b] {
        wait(&n.rx, |e| match e {
            Event::PairDone { ok, error, .. } => {
                assert!(*ok, "pareamento falhou: {error:?}");
                Some(())
            }
            _ => None,
        });
    }
    meet(a, b);
}

/// Cada um sabe onde o outro está (no app, é a descoberta que faz isso).
fn meet(a: &Node, b: &Node) {
    a.eng.set_manual_addr(&b.id(), b.addr());
    b.eng.set_manual_addr(&a.id(), a.addr());
}

fn linked(a: &Node, b: &Node) {
    until(&format!("ligar {} e {}", a.name, b.name), || {
        a.connected(b) && b.connected(a)
    });
    // Se os dois ligaram ao mesmo tempo, o desempate acontece já.
    std::thread::sleep(Duration::from_millis(500));
}

fn duo() -> (Node, Node) {
    let (a, b) = (node("A"), node("B"));
    pair(&a, &b);
    linked(&a, &b);
    (a, b)
}

/// Cabeçalho de PNG com as dimensões pedidas e enchimento até `len`.
fn png(w: u32, h: u32, len: usize) -> Vec<u8> {
    let mut v = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR".to_vec();
    v.extend(w.to_be_bytes());
    v.extend(h.to_be_bytes());
    while v.len() < len {
        v.push((v.len() % 251) as u8);
    }
    v
}

#[test]
fn entrega_texto_imagem_e_arquivo_sem_eco() {
    let (a, b) = duo();
    a.copy("olá, ação");
    let (id, p) = b.applied();
    assert_eq!(p, Payload::Text("olá, ação".into()));

    // O observador do sistema vê o que o app acabou de aplicar: é eco, não é cópia.
    assert!(b.clip().local_copy(LocalCopy::text("olá, ação")).is_none());

    let img = png(1920, 1080, 700_000);
    a.clip().local_copy(LocalCopy::image(img.clone())).unwrap();
    let (iid, p) = b.applied();
    assert_eq!(p, Payload::Image { png: img.clone() });
    assert_eq!(b.clip().payload(&iid), Some(Payload::Image { png: img }));

    let bytes: Vec<u8> = (0..900_000u32).map(|n| (n * 7 % 253) as u8).collect();
    a.clip()
        .local_copy(LocalCopy::file(
            "nota.pdf",
            "application/pdf",
            bytes.clone(),
        ))
        .unwrap();
    let (_, p) = b.applied();
    assert_eq!(
        p,
        Payload::File {
            name: "nota.pdf".into(),
            mime: "application/pdf".into(),
            bytes
        }
    );

    // Imagem acima de 50 MP e o que não é PNG: recusados, e o canal segue.
    a.clip()
        .local_copy(LocalCopy::image(png(10_000, 6_000, 5_000)))
        .unwrap();
    a.clip()
        .local_copy(LocalCopy::image(b"nao sou png".to_vec()))
        .unwrap();
    a.copy("depois");
    assert_eq!(b.applied().1, Payload::Text("depois".into()));
    assert_eq!(b.clip().history("", Some("image"), 10).unwrap().len(), 1);

    // E no outro sentido.
    b.copy("do B");
    assert_eq!(a.applied().1, Payload::Text("do B".into()));

    // Nada foi e voltou.
    settle();
    a.nothing_applied();
    b.nothing_applied();

    // Usar de novo um item recebido sobe na lista e vai ao outro.
    b.clip().touch(&id);
    assert_eq!(a.applied().0, id);
}

#[test]
fn nao_pareado_ou_desligado_e_recusado_antes_de_qualquer_dado() {
    let tmp = tempfile::tempdir().unwrap();
    let guest = Identity::generate();
    // O convidado está em peers.json desde antes da primeira abertura: nasce ligado.
    let dir = tmp.path().join("perfil");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("peers.json"),
        serde_json::json!([{"id": guest.id_hex(), "name": "convidado",
            "pubkey": hex::encode(guest.public()), "paired_at": 1000}])
        .to_string(),
    )
    .unwrap();
    let (eng, _rx) = start(tmp.path(), "A");
    let (clip, _crx) = eng.open_clip(false).unwrap();
    let pk = eng_public(&dir);
    let open = |who: &Identity| {
        let s = TcpStream::connect(("127.0.0.1", eng.port())).unwrap();
        s.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
        client_handshake(s, who, &pk)
    };
    let code = "0123456789abcdef0123456789abcdef";

    // Quem não é pareado nem passa do aperto de mãos.
    assert!(open(&Identity::generate()).is_err());

    // Pareado e ligado: entra.
    let (mut r, mut w) = open(&guest).unwrap();
    send_msg(&mut w, &Msg::Clip { code: code.into() }).unwrap();
    assert!(matches!(recv_msg(&mut r).unwrap(), Msg::ClipOk { .. }));
    drop((r, w));

    // Código inválido: fecha.
    let (mut r, mut w) = open(&guest).unwrap();
    send_msg(&mut w, &Msg::Clip { code: "x".into() }).unwrap();
    assert!(recv_msg(&mut r).is_err());

    // Desligado aqui: fecha sem responder.
    clip.set_device(&guest.id_hex(), false).unwrap();
    let (mut r, mut w) = open(&guest).unwrap();
    send_msg(&mut w, &Msg::Clip { code: code.into() }).unwrap();
    assert!(recv_msg(&mut r).is_err());

    assert!(clip.set_device("desconhecido", true).is_err());
    eng.shutdown();
}

fn eng_public(profile: &std::path::Path) -> Vec<u8> {
    let secret = std::fs::read(profile.join("identity.bin")).unwrap();
    Identity::from_secret_bytes(&secret)
        .unwrap()
        .public()
        .to_vec()
}

#[test]
fn desligar_com_item_na_fila_nao_entrega_o_resto() {
    let (a, b) = duo();
    for n in [&a, &b] {
        n.clip().update_settings(|s| s.max_blob_mb = 100).unwrap();
    }
    for (quem_desliga, nome) in [(&b, "f1"), (&a, "f2")] {
        let before = b.clip().history("", Some("file"), 10).unwrap().len();
        a.clip()
            .local_copy(LocalCopy::file(nome, "", vec![7; 60_000_000]))
            .unwrap();
        let depois = format!("{nome} texto na fila");
        a.copy(&depois);
        let outro = if quem_desliga.id() == a.id() { &b } else { &a };
        quem_desliga.on(outro, false);
        assert!(!quem_desliga.connected(outro));
        settle();
        assert_eq!(
            b.clip().history("", Some("file"), 10).unwrap().len(),
            before
        );
        assert!(!b.has(&depois));

        // Religar não manda o que ficou para trás.
        quem_desliga.on(outro, true);
        linked(&a, &b);
        a.copy(&format!("{nome} novo"));
        b.gets(&format!("{nome} novo"));
        assert_eq!(
            b.clip().history("", Some("file"), 10).unwrap().len(),
            before
        );
        assert!(!b.has(&depois));
    }
}

#[test]
fn religar_conta_do_zero_nos_dois_lados() {
    let (a, b) = duo();
    a.copy("a antes");
    b.gets("a antes");
    a.on(&b, false);
    until("B perder o canal", || !b.connected(&a));
    a.copy("a passado");
    b.copy("b passado"); // B nem sabe que foi desligado: guarda para entregar depois
    settle();
    assert!(!b.has("a passado") && !a.has("b passado"));

    a.on(&b, true);
    linked(&a, &b);
    a.copy("a novo");
    b.copy("b novo");
    b.gets("a novo");
    a.gets("b novo");
    settle();
    assert!(!b.has("a passado"), "A mandou o que copiou desligado");
    assert!(!a.has("b passado"), "B mandou o que copiou desligado");
}

#[test]
fn tres_aparelhos_sem_repasse_ao_desligado() {
    let (a, b, c) = (node("A"), node("B"), node("C"));
    pair(&a, &b);
    pair(&b, &c);
    pair(&a, &c);
    linked(&a, &b);
    linked(&b, &c);
    linked(&a, &c);
    a.on(&c, false);

    a.copy("só para B");
    b.gets("só para B");
    c.copy("do C");
    b.gets("do C");
    // B e C se reencontram: o inventário também não entrega o que veio de A.
    c.clip().set_standby(true);
    c.clip().set_standby(false);
    linked(&b, &c);
    b.copy("do B");
    c.gets("do B");
    a.gets("do B");
    settle();
    assert!(!c.has("só para B"));
    assert!(!a.has("do C"));

    // Recebido e depois recopiado em B (passado o tempo do eco): aí é cópia de B, e vai.
    std::thread::sleep(Duration::from_millis(1500));
    b.copy("só para B");
    c.gets("só para B");
}

#[test]
fn lista_ilegivel_ou_sumida_e_ninguem_ligado() {
    let (mut a, b) = duo();
    let list = a.dir().join("clip/aparelhos.json");
    for estrago in ["{ lixo", ""] {
        a.stop();
        if estrago.is_empty() {
            std::fs::remove_file(&list).unwrap();
        } else {
            std::fs::write(&list, estrago).unwrap();
        }
        a.restart();
        meet(&a, &b);
        assert!(a.clip().devices().iter().all(|d| !d.on));
        assert!(a.eng.clip_status().warning.is_some());
        let t = format!("secreto {estrago}");
        a.copy(&t);
        settle();
        assert!(!b.has(&t) && !a.connected(&b));

        // Ligar de novo conserta, sem mandar o passado.
        a.on(&b, true);
        assert!(a.eng.clip_status().warning.is_none());
        linked(&a, &b);
        a.copy(&format!("novo {estrago}"));
        b.gets(&format!("novo {estrago}"));
        assert!(!b.has(&t));
    }
}

#[test]
fn pausa_e_espera_nao_enviam_nem_recebem() {
    let (a, b) = duo();
    for modo in ["pausa", "espera"] {
        let set = |on: bool| match modo {
            "pausa" => b.clip().set_paused(on).unwrap(),
            _ => b.clip().set_standby(on),
        };
        set(true);
        let state = if modo == "pausa" { "paused" } else { "standby" };
        assert_eq!(b.eng.clip_status().state, state);
        assert!(!b.connected(&a));
        until("A perder o canal", || !a.connected(&b));
        let (da, db) = (format!("A {modo}"), format!("B {modo}"));
        a.copy(&da);
        assert!(b.clip().local_copy(LocalCopy::text(&db)).is_none());
        settle();
        assert!(!b.has(&da) && !a.connected(&b));

        set(false);
        assert_eq!(b.eng.clip_status().state, "active");
        linked(&a, &b);
        b.copy(&format!("{db} depois"));
        a.gets(&format!("{db} depois"));
        assert!(!a.has(&db));
    }
}

#[test]
fn desfazer_o_par_derruba_e_par_novo_entra_ligado() {
    let (a, b) = duo();
    a.copy("antes");
    b.gets("antes");
    a.eng.unpair(&b.id()).unwrap();
    assert!(!a.clip().device_on(&b.id()) && !a.connected(&b));
    until("B perder o canal", || !b.connected(&a));
    a.copy("sem par A");
    b.copy("sem par B");
    settle();
    assert!(!b.has("sem par A") && !a.has("sem par B"));

    // Par refeito: entra ligado, a partir de agora.
    pair(&a, &b);
    assert!(a.clip().device_on(&b.id()) && b.clip().device_on(&a.id()));
    linked(&a, &b);
    a.copy("par novo");
    b.gets("par novo");
    settle();
    assert!(!b.has("sem par A") && !a.has("sem par B"));

    // Desligado e pareado de novo: vale a escolha feita no pareamento, e o passado não vai.
    a.on(&b, false);
    a.copy("enquanto desligado");
    pair_with(&a, &b, false);
    assert!(!a.clip().device_on(&b.id()));
    pair(&a, &b);
    assert!(a.clip().device_on(&b.id()));
    linked(&a, &b);
    a.copy("ligado de novo");
    b.gets("ligado de novo");
    settle();
    assert!(!b.has("enquanto desligado"));
}

#[test]
fn reinicio_com_item_pendente_entrega() {
    let (mut a, mut b) = duo();
    b.stop();
    until("A perder o canal", || !a.connected(&b));
    a.copy("pendente");
    a.stop();
    a.restart();
    b.restart();
    meet(&a, &b);
    b.gets("pendente");
    // Reposição entra na lista, mas não toma a área de transferência.
    b.nothing_applied();
}

#[test]
fn entrada_anterior_ao_pareamento_nao_vale() {
    let (mut a, b) = duo();
    a.stop();
    let list = a.dir().join("clip/aparelhos.json");
    let mut v: serde_json::Value = serde_json::from_slice(&std::fs::read(&list).unwrap()).unwrap();
    v[b.id()]["desde"] = serde_json::json!(1);
    std::fs::write(&list, v.to_string()).unwrap();
    a.restart();
    meet(&a, &b);
    assert!(!a.clip().device_on(&b.id()));
    a.copy("secreto");
    settle();
    assert!(!b.has("secreto"));
}

#[test]
fn primeira_abertura_liga_os_ja_pareados_e_so_ela() {
    let (mut a, mut b, c) = (old_node("A"), old_node("B"), old_node("C"));
    pair(&a, &b);
    assert_eq!(a.eng.clip_status().state, "off");
    a.open();
    b.open();
    linked(&a, &b);
    assert!(a.eng.open_clip(false).is_err(), "já está aberta");

    // Pareado, ou par refeito, com a área de transferência fechada (como numa versão antiga que
    // não a conhece): fica desligado até alguém ligar.
    assert!(a.clip().device_on(&b.id()));
    a.eng.close_clip();
    pair(&a, &c);
    pair(&a, &b);
    a.open();
    assert!(!a.clip().device_on(&c.id()));
    assert!(!a.clip().device_on(&b.id()));
}

#[test]
fn parear_com_a_area_desligada_nasce_desligado() {
    let (a, b) = (node("A"), node("B"));
    pair_with(&a, &b, false);
    a.copy("sem ligar A");
    b.copy("sem ligar B");
    settle();
    assert!(!a.clip().device_on(&b.id()));
    assert!(!a.connected(&b) && !b.connected(&a));
    assert!(!b.has("sem ligar A") && !a.has("sem ligar B"));
}

/// Relógio adiantado do outro lado: o item entra uma vez e, apagado aqui, não volta.
#[test]
fn item_com_hora_no_futuro_nao_volta_depois_de_apagado() {
    let (a, b) = duo();
    b.clip().set_standby(true);
    until("A perder o canal", || !a.connected(&b));
    a.copy("do futuro");
    let db = rusqlite::Connection::open(a.dir().join("clip/historico.db")).unwrap();
    db.busy_timeout(Duration::from_secs(10)).unwrap();
    db.execute("UPDATE items SET copiado_aqui = copiado_aqui + 3600000", [])
        .unwrap();
    b.clip().set_standby(false);
    linked(&a, &b);
    b.gets("do futuro");
    let id = b.clip().history("", None, 500).unwrap()[0].id.clone();
    b.clip().delete(&id).unwrap();
    for _ in 0..2 {
        b.clip().set_standby(true);
        until("A perder o canal", || !a.connected(&b));
        b.clip().set_standby(false);
        linked(&a, &b);
    }
    settle();
    assert!(!b.has("do futuro"));
}

#[test]
fn historico_corrompido_nao_derruba_o_envio() {
    let (mut a, b) = (old_node("A"), old_node("B"));
    let dir = a.dir().join("clip");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("historico.db"), vec![b'x'; 8192]).unwrap();
    assert!(a.eng.open_clip(false).is_err());
    let st = a.eng.clip_status();
    assert!(st.state == "error" && st.error.is_some());
    pair(&a, &b);
    envia_arquivo(&a, &b);
    // Consertado, abre sem reiniciar o app.
    std::fs::remove_file(dir.join("historico.db")).unwrap();
    a.open();
    assert_eq!(a.eng.clip_status().state, "active");
}

fn envia_arquivo(a: &Node, b: &Node) {
    let f = a.tmp.path().join("arquivo.bin");
    std::fs::write(&f, vec![3u8; 300_000]).unwrap();
    a.eng.send(&[b.id()], vec![f]).unwrap();
    let t = wait(&a.rx, |e| match e {
        Event::Transfer(t) if t.finished && t.dir == "send" => Some(t.clone()),
        _ => None,
    });
    assert_eq!(t.state, "done", "{:?}", t.error);
    assert!(b.tmp.path().join("recebidos/arquivo.bin").is_file());
}

#[test]
fn versao_antiga_nao_recebe_nada_e_segue_trocando_arquivos() {
    let (a, b) = (node("A"), old_node("antigo"));
    pair(&a, &b);
    a.copy("secreto");
    settle();
    assert!(!a.connected(&b));
    envia_arquivo(&a, &b);
    envia_arquivo(&b, &a);
}

#[test]
fn quem_fecha_ao_receber_clip_e_chamado_cada_vez_menos() {
    let tmp = tempfile::tempdir().unwrap();
    let old = Arc::new(Identity::generate());
    let dir = tmp.path().join("perfil");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("peers.json"),
        serde_json::json!([{"id": old.id_hex(), "name": "antigo",
            "pubkey": hex::encode(old.public()), "paired_at": 1000}])
        .to_string(),
    )
    .unwrap();
    let (eng, _rx) = start(tmp.path(), "A");
    let pk = eng_public(&dir);
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    eng.set_manual_addr(&old.id_hex(), l.local_addr().unwrap());
    let calls = Arc::new(AtomicUsize::new(0));
    let c2 = calls.clone();
    std::thread::spawn(move || {
        for s in l.incoming() {
            let mut s = s.unwrap();
            read_preamble(&mut s).unwrap();
            let pk = pk.clone();
            let (_, mut r, _w) = server_handshake(s, &old, move |_| Some(pk.clone())).unwrap();
            // A primeira e única coisa que chega é o `clip`: nenhum dado.
            assert!(matches!(recv_msg(&mut r).unwrap(), Msg::Clip { .. }));
            c2.fetch_add(1, SeqCst);
        }
    });
    let (clip, _crx) = eng.open_clip(false).unwrap();
    clip.local_copy(LocalCopy::text("secreto")).unwrap();
    std::thread::sleep(Duration::from_secs(14));
    let n = calls.load(SeqCst);
    assert!((2..=4).contains(&n), "{n} chamadas em 14 s");
    eng.shutdown();
}
