//! Identificação do equipamento pelo prompt e troca de equipamento no mesmo IP.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use rumvex_store::{
    DescriptionSource, HostKeyCheck, MemorySecretStore, NameOutcome, Protocol, Store, StoreError,
};

const IP: &str = "192.0.2.10";

fn store() -> (Store, i64) {
    let s = Store::open_in_memory(Box::new(MemorySecretStore::new())).unwrap();
    let id = s.ensure_host(IP, 22, Protocol::Ssh).unwrap().id;
    (s, id)
}

#[test]
fn nome_do_prompt_e_salvo_sozinho_e_guarda_o_anterior() {
    let (s, id) = store();
    let nota = |n: &str| s.note_detected_name(id, n, false).unwrap();
    assert_eq!(nota("PADARIA-CENTRAL"), NameOutcome::Saved);
    assert_eq!(nota("padaria-central"), NameOutcome::Saved);
    assert_eq!(s.host(id).unwrap().previous_description, None);
    assert_eq!(nota("MERCADO-SUL"), NameOutcome::Saved);
    let h = s.host(id).unwrap();
    assert_eq!(h.description.as_deref(), Some("MERCADO-SUL"));
    assert_eq!(h.previous_description.as_deref(), Some("padaria-central"));
}

#[test]
fn prompt_generico_pede_nome_so_enquanto_nao_tem() {
    let (s, id) = store();
    let generico = || s.note_detected_name(id, "Router", true).unwrap();
    assert_eq!(generico(), NameOutcome::NeedsName);
    assert_eq!(s.host(id).unwrap().description, None);
    assert_eq!(
        generico(),
        NameOutcome::NeedsName,
        "ignorou: pergunta de novo"
    );
    s.set_description(id, Some("Padaria Central")).unwrap();
    assert_eq!(generico(), NameOutcome::Unchanged);
}

#[test]
fn nome_digitado_so_gera_pergunta_quando_o_prompt_muda() {
    let (s, id) = store();
    s.set_description(id, Some("Padaria Central")).unwrap();
    let nota = |n: &str| s.note_detected_name(id, n, false).unwrap();
    let difere = NameOutcome::Differs {
        saved: "Padaria Central".into(),
    };
    // Apelido diferente do hostname: normal, não incomoda.
    assert_eq!(nota("CPE-0123"), NameOutcome::Unchanged);
    assert_eq!(nota("cpe-0123"), NameOutcome::Unchanged);
    // Mudou: pergunta até alguém responder.
    assert_eq!(nota("MERCADO-SUL"), difere);
    assert_eq!(nota("MERCADO-SUL"), difere);
    s.resolve_detected_name(id, "MERCADO-SUL", false).unwrap();
    assert_eq!(nota("MERCADO-SUL"), NameOutcome::Unchanged);
    assert_eq!(
        s.host(id).unwrap().description.as_deref(),
        Some("Padaria Central")
    );

    assert_eq!(nota("FARMACIA-01"), difere);
    s.resolve_detected_name(id, "FARMACIA-01", true).unwrap();
    let h = s.host(id).unwrap();
    assert_eq!(h.description.as_deref(), Some("FARMACIA-01"));
    assert_eq!(h.description_source, Some(DescriptionSource::Prompt));
    assert_eq!(h.previous_description.as_deref(), Some("Padaria Central"));
}

#[test]
fn equipamento_que_era_generico_e_ganhou_nome_gera_pergunta() {
    let (s, id) = store();
    s.note_detected_name(id, "Router", true).unwrap();
    s.set_description(id, Some("Padaria Central")).unwrap();
    assert!(matches!(
        s.note_detected_name(id, "MERCADO-SUL", false).unwrap(),
        NameOutcome::Differs { .. }
    ));
}

#[test]
fn nome_do_prompt_malicioso_e_recusado() {
    let (s, id) = store();
    for ruim in ["a\u{1b}[31mb", "a  b", "", "a\u{202E}b", "a\u{a0}b"] {
        assert!(s.note_detected_name(id, ruim, false).is_err());
        assert!(s.note_detected_name(id, ruim, true).is_err());
        assert!(s.resolve_detected_name(id, ruim, true).is_err());
    }
    assert!(matches!(
        s.resolve_detected_name(999, "X1", true),
        Err(StoreError::NotFound)
    ));
}

#[test]
fn nome_com_espaco_do_routeros_e_salvo() {
    let (s, id) = store();
    let nota = s.note_detected_name(id, "LOJA CENTRO 01", false).unwrap();
    assert_eq!(nota, NameOutcome::Saved);
    assert_eq!(
        s.host(id).unwrap().description.as_deref(),
        Some("LOJA CENTRO 01")
    );
}

#[test]
fn outro_equipamento_no_mesmo_ip_nao_herda_nada_do_antigo() {
    let (s, id) = store();
    let outro = s.ensure_host(IP, 2222, Protocol::Ssh).unwrap();
    let pasta = s.create_folder("CLIENTES", None).unwrap();
    s.move_host(id, Some(pasta.id)).unwrap();
    s.set_description(id, Some("Padaria Central")).unwrap();
    s.remember_login(id, "noc", "senha", true).unwrap();
    s.set_host_legacy_algorithms(id, true).unwrap();
    for porta in [22, 2222] {
        s.trust_host_key(IP, porta, "ssh-ed25519", "SHA256:antiga")
            .unwrap();
    }

    let antiga = s.known_host(IP, 22).unwrap().unwrap();
    s.replace_equipment(&antiga, "ssh-ed25519", "SHA256:nova")
        .unwrap();
    // A chave registrada já não é a que o usuário viu: não troca de novo.
    assert!(matches!(
        s.replace_equipment(&antiga, "ssh-ed25519", "SHA256:outra"),
        Err(StoreError::Conflict(_))
    ));
    let h = s.host(id).unwrap();
    assert_eq!((h.description, h.credential_id), (None, None));
    assert!(!h.legacy_algorithms);
    assert_eq!(h.previous_description.as_deref(), Some("Padaria Central"));
    assert_eq!(h.folder_id, Some(pasta.id), "a pasta continua");
    let chave = |porta| {
        s.check_host_key(IP, porta, "ssh-ed25519", "SHA256:nova")
            .unwrap()
    };
    assert_eq!(chave(22), HostKeyCheck::Trusted);
    assert!(matches!(chave(2222), HostKeyCheck::Changed { .. }));
    assert_eq!(s.host(outro.id).unwrap(), outro, "outra porta não muda");
    // A credencial compartilhada continua para os outros hosts.
    assert_eq!(s.credentials().unwrap().len(), 1);
}

#[test]
fn esquecer_a_host_key_tambem_desliga_a_senha_salva() {
    let (s, id) = store();
    s.remember_login(id, "noc", "senha", true).unwrap();
    s.trust_host_key(IP, 22, "ssh-ed25519", "SHA256:antiga")
        .unwrap();
    s.forget_host_key(IP, 22).unwrap();
    assert!(s.known_host(IP, 22).unwrap().is_none());
    assert_eq!(s.host(id).unwrap().credential_id, None);
    assert_eq!(s.credentials().unwrap().len(), 1, "a credencial continua");
}

#[test]
fn no_telnet_nome_que_muda_pergunta_em_vez_de_trocar_sozinho() {
    let (s, _) = store();
    let id = s.ensure_host(IP, 23, Protocol::Telnet).unwrap().id;
    let nota = |n: &str| s.note_detected_name(id, n, false).unwrap();
    let difere = NameOutcome::Differs {
        saved: "PADARIA-01".into(),
    };
    assert_eq!(nota("PADARIA-01"), NameOutcome::Saved);
    assert_eq!(nota("MERCADO-01"), difere);
    let nome = || s.host(id).unwrap().description.unwrap();
    assert_eq!(nome(), "PADARIA-01");
    s.resolve_detected_name(id, "MERCADO-01", false).unwrap();
    assert_eq!(nota("MERCADO-01"), NameOutcome::Unchanged);
    assert_eq!(nota("PADARIA-01"), NameOutcome::Saved);
    assert_eq!(nota("MERCADO-01"), difere, "voltou a mudar: pergunta");
    s.resolve_detected_name(id, "MERCADO-01", true).unwrap();
    assert_eq!(nome(), "MERCADO-01");
}
