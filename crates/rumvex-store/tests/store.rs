//! Regras do ADR-0003 contra um SQLite real (arquivo ou memória) e cofre em memória.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};

use rumvex_store::{
    Credential, DescriptionSource, HostKeyCheck, MemorySecretStore, NewHost, OrderItem, Protocol,
    Result, SecretStore, SecretString, Shortcut, Store, StoreError, TROUBLESHOOTING_FOLDER,
};

fn memoria() -> Store {
    Store::open_in_memory(Box::new(MemorySecretStore::new())).unwrap()
}

fn host<'a>(address: &'a str, credential_id: Option<i64>) -> NewHost<'a> {
    NewHost {
        address,
        port: 22,
        protocol: Protocol::Ssh,
        credential_id,
        folder_id: None,
        description: None,
    }
}

/// Pasta temporária própria do teste, apagada no fim.
struct TempDir(PathBuf);

impl TempDir {
    fn new() -> Self {
        static N: AtomicU32 = AtomicU32::new(0);
        let dir = std::env::temp_dir().join(format!(
            "rumvex-store-{}-{}",
            std::process::id(),
            N.fetch_add(1, Ordering::SeqCst)
        ));
        std::fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
fn senha_vai_para_o_cofre_e_nunca_para_o_arquivo_sqlite() {
    let dir = TempDir::new();
    let db = dir.0.join("rumvex.db");
    let senha = "S3nh4-Sup3r-S3cr3t4-NOC";
    {
        let store = Store::open(&db, Box::new(MemorySecretStore::new())).unwrap();
        let cred = store
            .create_credential("TACACS NOC", "noc.user", Some(senha))
            .unwrap();
        assert_eq!(
            store
                .credential_password(cred.id)
                .unwrap()
                .as_ref()
                .map(SecretString::expose),
            Some(senha)
        );
        store
            .create_host(&host("192.0.2.33", Some(cred.id)))
            .unwrap();
    }
    // Varre o banco e os arquivos do WAL: a senha não pode aparecer em nenhum.
    for entry in std::fs::read_dir(&dir.0).unwrap() {
        let bytes = std::fs::read(entry.unwrap().path()).unwrap();
        assert!(
            !bytes.windows(senha.len()).any(|w| w == senha.as_bytes()),
            "senha encontrada em arquivo do banco"
        );
    }
}

#[test]
fn reabrir_o_banco_mantem_os_dados_e_nao_reaplica_migracao() {
    let dir = TempDir::new();
    let db = dir.0.join("rumvex.db");
    {
        let store = Store::open(&db, Box::new(MemorySecretStore::new())).unwrap();
        store.create_host(&host("198.51.100.101", None)).unwrap();
    }
    let store = Store::open(&db, Box::new(MemorySecretStore::new())).unwrap();
    assert_eq!(store.hosts().unwrap().len(), 1);
}

#[test]
fn banco_de_versao_mais_nova_e_recusado() {
    let dir = TempDir::new();
    let db = dir.0.join("rumvex.db");
    // Simula um banco gravado por uma versão futura do app.
    let conn = rusqlite::Connection::open(&db).unwrap();
    conn.pragma_update(None, "user_version", 999).unwrap();
    drop(conn);

    let erro = Store::open(&db, Box::new(MemorySecretStore::new())).unwrap_err();
    assert!(
        matches!(erro, StoreError::SchemaTooNew { found: 999, .. }),
        "{erro:?}"
    );
}

#[test]
fn credencial_compartilhada_troca_senha_uma_vez_para_todos() {
    let store = memoria();
    let cred = store
        .create_credential("TACACS NOC", "noc", Some("antiga"))
        .unwrap();
    let a = store
        .create_host(&host("198.51.100.101", Some(cred.id)))
        .unwrap();
    let b = store
        .create_host(&host("198.51.100.102", Some(cred.id)))
        .unwrap();
    store.set_credential_password(cred.id, "nova").unwrap();

    for h in [a, b] {
        let cid = store.host(h.id).unwrap().credential_id.unwrap();
        assert_eq!(
            store
                .credential_password(cid)
                .unwrap()
                .as_ref()
                .map(SecretString::expose),
            Some("nova")
        );
    }
    assert!(store.credential_has_password(cred.id).unwrap());
}

#[test]
fn apagar_credencial_apaga_a_senha_e_hosts_voltam_a_pedir_login() {
    let segredos = std::sync::Arc::new(MemorySecretStore::new());
    let store = Store::open_in_memory(Box::new(Compartilhado(segredos.clone()))).unwrap();
    let cred = store.create_credential("NOC", "noc", Some("x")).unwrap();
    let h = store
        .create_host(&host("198.51.100.101", Some(cred.id)))
        .unwrap();

    store.delete_credential(cred.id).unwrap();

    assert_eq!(store.host(h.id).unwrap().credential_id, None);
    assert!(
        segredos
            .get(&format!("credential:{}", cred.id))
            .unwrap()
            .is_none()
    );
    assert!(matches!(
        store.credential(cred.id),
        Err(StoreError::NotFound)
    ));
}

#[test]
fn cofre_com_falha_nao_deixa_credencial_sem_senha_no_banco() {
    let store = Store::open_in_memory(Box::new(CofreQuebrado)).unwrap();
    let erro = store
        .create_credential("NOC", "noc", Some("x"))
        .unwrap_err();
    assert!(matches!(erro, StoreError::Secret));
    assert!(store.credentials().unwrap().is_empty());
}

#[test]
fn nome_de_credencial_repetido_e_conflito() {
    let store = memoria();
    store.create_credential("NOC", "a", None).unwrap();
    assert!(matches!(
        store.create_credential("NOC", "b", None),
        Err(StoreError::Conflict(_))
    ));
}

#[test]
fn ultima_credencial_usada_pre_preenche_o_login() {
    let store = memoria();
    assert_eq!(store.last_used_credential().unwrap(), None);
    let noc = store.create_credential("NOC", "noc", None).unwrap();
    let h = store
        .create_host(&host("198.51.100.101", Some(noc.id)))
        .unwrap();
    store.mark_host_used(h.id).unwrap();
    assert_eq!(store.last_used_credential().unwrap(), Some(noc));
}

#[test]
fn host_e_unico_por_endereco_porta_e_protocolo_com_endereco_normalizado() {
    let store = memoria();
    store.create_host(&host("Router.Local", None)).unwrap();
    assert!(matches!(
        store.create_host(&host("router.local", None)),
        Err(StoreError::Conflict(_))
    ));
    // Mesmo endereço em Telnet é outro host.
    let telnet = NewHost {
        port: 23,
        protocol: Protocol::Telnet,
        ..host("router.local", None)
    };
    store.create_host(&telnet).unwrap();

    let achado = store
        .find_host(" ROUTER.local ", 22, Protocol::Ssh)
        .unwrap()
        .unwrap();
    assert_eq!(achado.address, "router.local");
    assert!(
        store
            .find_host("router.local", 2222, Protocol::Ssh)
            .unwrap()
            .is_none()
    );
}

#[test]
fn host_com_credencial_inexistente_e_recusado() {
    let store = memoria();
    assert!(matches!(
        store.create_host(&host("198.51.100.101", Some(42))),
        Err(StoreError::Conflict(_))
    ));
}

#[test]
fn nome_detectado_preenche_mas_nunca_sobrescreve_o_manual() {
    let store = memoria();
    let h = store.create_host(&host("192.0.2.33", None)).unwrap();

    assert!(
        store
            .apply_detected_description(h.id, "RTR-LAB-01")
            .unwrap()
    );
    let lido = store.host(h.id).unwrap();
    assert_eq!(lido.description.as_deref(), Some("RTR-LAB-01"));
    assert_eq!(lido.description_source, Some(DescriptionSource::Prompt));

    // Hostname mudou no equipamento: detecção nova atualiza a detectada.
    assert!(store.apply_detected_description(h.id, "RTR-NOVO").unwrap());

    store.set_description(h.id, Some("Meu nome")).unwrap();
    assert!(!store.apply_detected_description(h.id, "OUTRO").unwrap());
    let lido = store.host(h.id).unwrap();
    assert_eq!(lido.description.as_deref(), Some("Meu nome"));
    assert_eq!(lido.description_source, Some(DescriptionSource::Manual));

    // Limpar a manual libera a detecção de novo.
    store.set_description(h.id, None).unwrap();
    assert!(store.apply_detected_description(h.id, "RTR-NOVO").unwrap());

    assert!(matches!(
        store.apply_detected_description(999, "X"),
        Err(StoreError::NotFound)
    ));
}

#[test]
fn description_informada_na_criacao_conta_como_manual() {
    let store = memoria();
    let h = store
        .create_host(&NewHost {
            description: Some("Core LAB"),
            ..host("198.51.100.101", None)
        })
        .unwrap();
    assert_eq!(h.description_source, Some(DescriptionSource::Manual));
    assert!(!store.apply_detected_description(h.id, "X").unwrap());
}

#[test]
fn host_key_tofu_confia_desconhece_e_bloqueia_mudanca() {
    let store = memoria();
    let (ip, porta) = ("192.0.2.33", 22);
    assert_eq!(
        store
            .check_host_key(ip, porta, "ssh-ed25519", "SHA256:aaa")
            .unwrap(),
        HostKeyCheck::Unknown
    );
    store
        .trust_host_key(ip, porta, "ssh-ed25519", "SHA256:aaa")
        .unwrap();
    assert_eq!(
        store
            .check_host_key(ip, porta, "ssh-ed25519", "SHA256:aaa")
            .unwrap(),
        HostKeyCheck::Trusted
    );
    assert!(matches!(
        store
            .check_host_key(ip, porta, "ssh-ed25519", "SHA256:bbb")
            .unwrap(),
        HostKeyCheck::Changed { .. }
    ));
    // Outro tipo de chave também conta como mudança.
    assert!(matches!(
        store
            .check_host_key(ip, porta, "ssh-rsa", "SHA256:aaa")
            .unwrap(),
        HostKeyCheck::Changed { .. }
    ));
    // Confiar de novo não substitui em silêncio.
    assert!(matches!(
        store.trust_host_key(ip, porta, "ssh-ed25519", "SHA256:bbb"),
        Err(StoreError::Conflict(_))
    ));
    // Só esquecendo de propósito.
    store.forget_host_key(ip, porta).unwrap();
    assert_eq!(
        store
            .check_host_key(ip, porta, "ssh-ed25519", "SHA256:bbb")
            .unwrap(),
        HostKeyCheck::Unknown
    );
}

#[test]
fn pasta_com_conteudo_nao_e_apagada() {
    let store = memoria();
    let pasta = store.create_folder("LAB", None).unwrap();
    let sub = store.create_folder("RTR", Some(pasta.id)).unwrap();
    let h = store
        .create_host(&NewHost {
            folder_id: Some(sub.id),
            ..host("198.51.100.101", None)
        })
        .unwrap();

    let r = store.delete_folder(pasta.id);
    assert!(matches!(r, Err(StoreError::Conflict(_))), "{r:?}");
    assert!(matches!(
        store.delete_folder(sub.id),
        Err(StoreError::Conflict(_))
    ));

    store.move_host(h.id, None).unwrap();
    store.delete_folder(sub.id).unwrap();
    store.delete_folder(pasta.id).unwrap();
    assert!(store.folders().unwrap().is_empty());
}

#[test]
fn entradas_invalidas_sao_recusadas() {
    let store = memoria();
    assert!(matches!(
        store.create_host(&host("", None)),
        Err(StoreError::Invalid(_))
    ));
    assert!(matches!(
        store.create_host(&NewHost {
            port: 0,
            ..host("198.51.100.101", None)
        }),
        Err(StoreError::Invalid(_))
    ));
    assert!(matches!(
        store.create_credential("NOC", "noc", Some("")),
        Err(StoreError::Invalid(_))
    ));
    let h = store.create_host(&host("198.51.100.101", None)).unwrap();
    assert!(matches!(
        store.apply_detected_description(h.id, "a\u{1b}[31mb"),
        Err(StoreError::Invalid(_))
    ));
}

#[test]
fn credencial_nova_nao_herda_senha_de_credencial_apagada() {
    // Achado A1: id reaproveitado não pode reaproveitar a senha.
    let store = memoria();
    let velha = store
        .create_credential("A", "a", Some("senha-da-A"))
        .unwrap();
    store.delete_credential(velha.id).unwrap();
    let nova = store.create_credential("B", "b", None).unwrap();
    assert!(store.credential_password(nova.id).unwrap().is_none());
}

#[test]
fn banco_recriado_nao_herda_senhas_do_cofre() {
    // O cofre do Windows sobrevive ao arquivo do banco.
    let segredos = std::sync::Arc::new(MemorySecretStore::new());
    let antigo = Store::open_in_memory(Box::new(Compartilhado(segredos.clone()))).unwrap();
    antigo
        .create_credential("A", "a", Some("senha-antiga"))
        .unwrap();
    drop(antigo);

    let novo = Store::open_in_memory(Box::new(Compartilhado(segredos))).unwrap();
    let cred = novo.create_credential("A", "a", None).unwrap();
    assert!(novo.credential_password(cred.id).unwrap().is_none());
}

#[test]
fn falha_do_cofre_ao_apagar_mantem_a_credencial_para_tentar_de_novo() {
    let store = memoria_com(Box::new(CofreQueNaoApaga(MemorySecretStore::new())));
    let cred = store.create_credential("NOC", "noc", Some("x")).unwrap();
    assert!(matches!(
        store.delete_credential(cred.id),
        Err(StoreError::Secret)
    ));
    assert!(store.credential(cred.id).is_ok());
}

#[test]
fn debug_do_segredo_nao_mostra_a_senha() {
    let store = memoria();
    let cred = store
        .create_credential("NOC", "noc", Some("abc-123"))
        .unwrap();
    let texto = format!("{:?}", store.credential_password(cred.id).unwrap());
    assert!(!texto.contains("abc-123"), "{texto}");
}

#[test]
fn nome_detectado_aceita_hostnames_reais_e_recusa_disfarces() {
    let store = memoria();
    let h = store.create_host(&host("198.51.100.101", None)).unwrap();
    for ok in ["RTR-LAB-01", "sw-core.example", "R1(config)", "noc@olt-01"] {
        assert!(store.apply_detected_description(h.id, ok).is_ok(), "{ok}");
    }
    for ruim in [
        "RTR\u{202E}10-BAL", // inverte o texto na tela
        "RTR\u{200B}X1",     // zero-width
        "nome com espaço",
        "rоuter", // "о" cirílico
        &"x".repeat(65),
    ] {
        assert!(
            matches!(
                store.apply_detected_description(h.id, ruim),
                Err(StoreError::Invalid(_))
            ),
            "{ruim:?}"
        );
    }
}

#[test]
fn description_manual_recusa_caracteres_invisiveis() {
    let store = memoria();
    let h = store.create_host(&host("198.51.100.101", None)).unwrap();
    store
        .set_description(h.id, Some("Core LAB — ação"))
        .unwrap();
    assert!(matches!(
        store.set_description(h.id, Some("Core\u{202E}BAL")),
        Err(StoreError::Invalid(_))
    ));
}

#[test]
fn endereco_so_aceita_ip_ou_hostname() {
    let store = memoria();
    for ok in [
        "192.0.2.33",
        "router-01.noc.local",
        "2001:db8::1",
        "fe80::1%eth0",
    ] {
        store.create_host(&host(ok, None)).unwrap();
    }
    for ruim in [
        "-oProxyCommand=calc",
        "a;b",
        "rоuter",
        "198.51.100.101/24",
        "user@host",
    ] {
        assert!(
            matches!(
                store.create_host(&host(ruim, None)),
                Err(StoreError::Invalid(_))
            ),
            "{ruim}"
        );
    }
    // IPv6 com e sem colchetes é o mesmo host.
    assert!(matches!(
        store.create_host(&host("[2001:DB8::1]", None)),
        Err(StoreError::Conflict(_))
    ));
}

fn senha_de(store: &Store, credential_id: i64) -> Option<String> {
    store
        .credential_password(credential_id)
        .unwrap()
        .map(|s| s.expose().to_owned())
}

#[test]
fn ensure_host_cria_uma_vez_e_reaproveita() {
    let store = memoria();
    let a = store
        .ensure_host("Router.LOCAL", 22, Protocol::Ssh)
        .unwrap();
    let b = store
        .ensure_host("router.local", 22, Protocol::Ssh)
        .unwrap();
    assert_eq!(a.id, b.id);
    assert_eq!(a.address, "router.local");
    assert!(!a.legacy_algorithms, "legado começa desligado");
    let outra_porta = store
        .ensure_host("router.local", 2222, Protocol::Ssh)
        .unwrap();
    assert_ne!(outra_porta.id, a.id);
}

#[test]
fn algoritmos_legados_por_host() {
    let store = memoria();
    let h = store
        .ensure_host("198.51.100.101", 22, Protocol::Ssh)
        .unwrap();
    store.set_host_legacy_algorithms(h.id, true).unwrap();
    assert!(store.host(h.id).unwrap().legacy_algorithms);
    store.set_host_legacy_algorithms(h.id, false).unwrap();
    assert!(!store.host(h.id).unwrap().legacy_algorithms);
    assert!(matches!(
        store.set_host_legacy_algorithms(999, true),
        Err(StoreError::NotFound)
    ));
}

/// Atalho: login salvo/não salvo, devolvendo a credencial ligada.
fn login(store: &Store, host_id: i64, user: &str, senha: &str, salvar: bool) -> Option<Credential> {
    store.remember_login(host_id, user, senha, salvar).unwrap()
}

#[test]
fn primeiro_login_cria_credencial_com_o_nome_do_usuario_e_liga_o_host() {
    let store = memoria();
    let h = store
        .ensure_host("198.51.100.101", 22, Protocol::Ssh)
        .unwrap();
    let cred = login(&store, h.id, "noc", "s3nha", true).unwrap();
    assert_eq!(cred.name, "noc");
    assert_eq!(cred.username, "noc");
    assert_eq!(store.host(h.id).unwrap().credential_id, Some(cred.id));
    assert_eq!(senha_de(&store, cred.id).as_deref(), Some("s3nha"));
}

#[test]
fn login_com_mesmo_usuario_reaproveita_a_credencial_compartilhada() {
    let store = memoria();
    let a = store
        .ensure_host("198.51.100.101", 22, Protocol::Ssh)
        .unwrap();
    let b = store
        .ensure_host("198.51.100.102", 22, Protocol::Ssh)
        .unwrap();
    let ca = login(&store, a.id, "noc", "antiga", true).unwrap();
    // Segundo equipamento, mesmo usuário, senha nova salva: atualiza para todos.
    let cb = login(&store, b.id, "noc", "nova", true).unwrap();
    assert_eq!(ca.id, cb.id);
    assert_eq!(store.credentials().unwrap().len(), 1);
    assert_eq!(senha_de(&store, ca.id).as_deref(), Some("nova"));
}

#[test]
fn login_sem_salvar_com_a_mesma_senha_liga_o_host_a_credencial_salva() {
    let store = memoria();
    let a = store
        .ensure_host("198.51.100.101", 22, Protocol::Ssh)
        .unwrap();
    let b = store
        .ensure_host("198.51.100.102", 22, Protocol::Ssh)
        .unwrap();
    let cred = login(&store, a.id, "noc", "tacacs", true).unwrap();
    let ligada = login(&store, b.id, "noc", "tacacs", false).unwrap();
    assert_eq!(ligada.id, cred.id);
    assert_eq!(store.host(b.id).unwrap().credential_id, Some(cred.id));
}

#[test]
fn login_sem_salvar_com_outra_senha_nao_herda_a_senha_salva() {
    // Revisão da etapa 6 (M2): o host B não pode passar a usar, sozinho, a senha de A.
    let store = memoria();
    let a = store
        .ensure_host("198.51.100.101", 22, Protocol::Ssh)
        .unwrap();
    let b = store
        .ensure_host("198.51.100.102", 22, Protocol::Ssh)
        .unwrap();
    let cred = login(&store, a.id, "noc", "senha-de-a", true).unwrap();

    assert_eq!(login(&store, b.id, "noc", "senha-de-b", false), None);
    assert_eq!(store.host(b.id).unwrap().credential_id, None);
    assert_eq!(senha_de(&store, cred.id).as_deref(), Some("senha-de-a"));
    // O login de B continua pré-preenchido pelo usuário da última credencial usada.
    store.mark_host_used(a.id).unwrap();
    assert_eq!(
        store
            .last_used_credential()
            .unwrap()
            .map(|c| c.username)
            .as_deref(),
        Some("noc")
    );
}

#[test]
fn login_sem_salvar_desliga_o_host_da_credencial_com_senha_velha() {
    let store = memoria();
    let h = store
        .ensure_host("198.51.100.101", 22, Protocol::Ssh)
        .unwrap();
    login(&store, h.id, "noc", "velha", true).unwrap();
    // A senha salva já não serve (trocou no TACACS); entrou digitando a nova sem salvar.
    assert_eq!(login(&store, h.id, "noc", "nova", false), None);
    assert_eq!(store.host(h.id).unwrap().credential_id, None);
}

#[test]
fn login_sem_salvar_de_usuario_novo_cria_credencial_sem_senha() {
    let store = memoria();
    let h = store
        .ensure_host("198.51.100.101", 22, Protocol::Ssh)
        .unwrap();
    let cred = login(&store, h.id, "admin", "x", false).unwrap();
    assert_eq!(senha_de(&store, cred.id), None);
    assert!(!store.credential_has_password(cred.id).unwrap());
    assert_eq!(store.host(h.id).unwrap().credential_id, Some(cred.id));
}

#[test]
fn login_com_outro_usuario_troca_a_credencial_do_host() {
    let store = memoria();
    let h = store
        .ensure_host("198.51.100.101", 22, Protocol::Ssh)
        .unwrap();
    let noc = login(&store, h.id, "noc", "a", true).unwrap();
    let admin = login(&store, h.id, "admin", "b", true).unwrap();
    assert_ne!(noc.id, admin.id);
    assert_eq!(store.host(h.id).unwrap().credential_id, Some(admin.id));
    // A credencial antiga continua para os outros hosts.
    assert_eq!(senha_de(&store, noc.id).as_deref(), Some("a"));
}

#[test]
fn nome_da_credencial_ocupado_ganha_sufixo() {
    let store = memoria();
    // Credencial chamada "noc" mas com outro usuário.
    store.create_credential("noc", "outro", None).unwrap();
    let h = store
        .ensure_host("198.51.100.101", 22, Protocol::Ssh)
        .unwrap();
    let cred = login(&store, h.id, "noc", "x", false).unwrap();
    assert_eq!(cred.name, "noc (2)");
    assert_eq!(cred.username, "noc");
}

#[test]
fn credencial_do_host_tem_prioridade_sobre_a_mais_recente() {
    let store = memoria();
    let a = store
        .ensure_host("198.51.100.101", 22, Protocol::Ssh)
        .unwrap();
    let b = store
        .ensure_host("198.51.100.102", 22, Protocol::Ssh)
        .unwrap();
    // Duas credenciais com o mesmo usuário (ex.: criadas à mão), sem senha.
    let antiga = store.create_credential("NOC antigo", "noc", None).unwrap();
    let nova = store.create_credential("NOC novo", "noc", None).unwrap();
    store.set_host_credential(a.id, Some(antiga.id)).unwrap();
    store.set_host_credential(b.id, Some(nova.id)).unwrap();
    store.mark_host_used(b.id).unwrap();

    assert_eq!(
        login(&store, a.id, "noc", "x", false).unwrap().id,
        antiga.id
    );
    // Host sem credencial: vai na usada mais recentemente.
    let c = store.ensure_host("192.0.2.203", 22, Protocol::Ssh).unwrap();
    assert_eq!(login(&store, c.id, "noc", "x", false).unwrap().id, nova.id);
}

#[test]
fn login_invalido_nao_grava_nada() {
    let store = memoria();
    let h = store
        .ensure_host("198.51.100.101", 22, Protocol::Ssh)
        .unwrap();
    assert!(matches!(
        store.remember_login(h.id, "  ", "x", true),
        Err(StoreError::Invalid(_))
    ));
    assert!(matches!(
        store.remember_login(h.id, "noc", "", true),
        Err(StoreError::Invalid(_))
    ));
    assert!(matches!(
        store.remember_login(h.id, "no\u{202E}c", "x", true),
        Err(StoreError::Invalid(_))
    ));
    assert!(matches!(
        store.remember_login(999, "noc", "x", true),
        Err(StoreError::NotFound)
    ));
    assert!(store.credentials().unwrap().is_empty());
}

fn memoria_com(cofre: Box<dyn SecretStore>) -> Store {
    Store::open_in_memory(cofre).unwrap()
}

// ------------------------------------------------------------ cofres de teste

/// Grava e lê, mas falha ao apagar.
struct CofreQueNaoApaga(MemorySecretStore);

impl SecretStore for CofreQueNaoApaga {
    fn set(&self, key: &str, secret: &str) -> Result<()> {
        self.0.set(key, secret)
    }
    fn get(&self, key: &str) -> Result<Option<SecretString>> {
        self.0.get(key)
    }
    fn delete(&self, _: &str) -> Result<()> {
        Err(StoreError::Secret)
    }
}

/// Compartilha o mesmo cofre em memória com o teste (para inspecionar o que ficou).
struct Compartilhado(std::sync::Arc<MemorySecretStore>);

impl SecretStore for Compartilhado {
    fn set(&self, key: &str, secret: &str) -> Result<()> {
        self.0.set(key, secret)
    }
    fn get(&self, key: &str) -> Result<Option<SecretString>> {
        self.0.get(key)
    }
    fn delete(&self, key: &str) -> Result<()> {
        self.0.delete(key)
    }
}

/// Cofre que sempre falha (ex.: Credential Manager indisponível).
struct CofreQuebrado;

impl SecretStore for CofreQuebrado {
    fn set(&self, _: &str, _: &str) -> Result<()> {
        Err(StoreError::Secret)
    }
    fn get(&self, _: &str) -> Result<Option<SecretString>> {
        Err(StoreError::Secret)
    }
    fn delete(&self, _: &str) -> Result<()> {
        Err(StoreError::Secret)
    }
}

#[test]
fn senha_do_enable_fica_separada_e_sai_junto_com_a_credencial() {
    let segredos = std::sync::Arc::new(MemorySecretStore::new());
    let store = Store::open_in_memory(Box::new(Compartilhado(segredos.clone()))).unwrap();
    let cred = store
        .create_login("Cliente Cisco", "cliente", Some("login"), None)
        .unwrap();
    assert!(cred.telnet && store.credential(cred.id).unwrap().telnet);
    assert!(!store.credential_has_enable(cred.id).unwrap());
    assert!(store.set_credential_enable(cred.id, "").is_err());
    assert!(store.set_credential_enable(cred.id, "a\nreload").is_err());

    store.set_credential_enable(cred.id, "en4ble").unwrap();
    let enable = store.credential_enable(cred.id).unwrap().unwrap();
    assert_eq!(enable.expose(), "en4ble");
    assert_eq!(senha_de(&store, cred.id).as_deref(), Some("login"));

    store.forget_credential_enable(cred.id).unwrap();
    assert!(!store.credential_has_enable(cred.id).unwrap());
    assert_eq!(
        senha_de(&store, cred.id).as_deref(),
        Some("login"),
        "login continua"
    );

    store.set_credential_enable(cred.id, "en4ble").unwrap();
    store.delete_credential(cred.id).unwrap();
    assert!(segredos.is_empty(), "nada fica no cofre");
    assert!(matches!(
        store.set_credential_enable(cred.id, "x"),
        Err(StoreError::NotFound)
    ));
}

#[test]
fn login_do_ssh_nao_vai_para_o_telnet_sem_o_usuario_liberar() {
    let store = memoria();
    let ssh = store.create_credential("NOC", "noc", Some("x")).unwrap();
    assert!(!ssh.telnet && !store.credential(ssh.id).unwrap().telnet);
    store.set_credential_telnet(ssh.id, true).unwrap();
    assert!(store.credentials().unwrap()[0].telnet);
    store.set_credential_telnet(ssh.id, false).unwrap();
    assert!(!store.credential(ssh.id).unwrap().telnet);
    assert!(matches!(
        store.set_credential_telnet(999, true),
        Err(StoreError::NotFound)
    ));
}

#[test]
fn login_novo_e_tudo_ou_nada() {
    let segredos = std::sync::Arc::new(MemorySecretStore::new());
    let store = Store::open_in_memory(Box::new(Compartilhado(segredos.clone()))).unwrap();
    // Enable inválido: nem a credencial nem a senha ficam.
    assert!(
        store
            .create_login("A", "a", Some("s"), Some("x\ry"))
            .is_err()
    );
    assert!(store.credentials().unwrap().is_empty() && segredos.is_empty());
    let c = store.create_login("A", "a", Some("s"), Some("e")).unwrap();
    assert_eq!(senha_de(&store, c.id).as_deref(), Some("s"));
    assert!(store.credential_has_enable(c.id).unwrap());
}

#[test]
fn comando_depois_do_login_e_uma_linha_so() {
    let store = memoria();
    let c = store.create_login("Cisco", "cliente", None, None).unwrap();
    assert_eq!(c.after_login, None);
    store
        .set_credential_after_login(c.id, Some("  show run  "))
        .unwrap();
    assert_eq!(
        store.credential(c.id).unwrap().after_login.as_deref(),
        Some("show run")
    );
    // Enter no meio viraria dois comandos no equipamento.
    assert!(
        store
            .set_credential_after_login(c.id, Some("show run\rreload"))
            .is_err()
    );
    assert!(
        store
            .set_credential_after_login(c.id, Some(&"x".repeat(201)))
            .is_err()
    );
    store.set_credential_after_login(c.id, Some(" ")).unwrap();
    assert_eq!(store.credentials().unwrap()[0].after_login, None);
    assert!(matches!(
        store.set_credential_after_login(999, None),
        Err(StoreError::NotFound)
    ));
}

#[test]
fn apagar_login_tira_do_host_e_libera_o_nome() {
    let segredos = std::sync::Arc::new(MemorySecretStore::new());
    let store = Store::open_in_memory(Box::new(Compartilhado(segredos.clone()))).unwrap();
    let cisco = store
        .create_login("Cisco", "cliente", Some("s"), Some("e"))
        .unwrap();
    let h = store
        .ensure_host("192.0.2.10", 23, Protocol::Telnet)
        .unwrap();
    store.set_host_credential(h.id, Some(cisco.id)).unwrap();

    store.delete_credential(cisco.id).unwrap();
    assert!(segredos.is_empty(), "senha e enable saem do cofre");
    assert_eq!(store.host(h.id).unwrap().credential_id, None);
    // O nome fica livre para um login novo.
    store.create_login("Cisco", "cliente", None, None).unwrap();
}

#[test]
fn credenciais_vao_para_outro_computador_so_com_a_senha_do_arquivo() {
    let origem = memoria();
    let cisco = origem
        .create_login("Cisco", "cliente", Some("l0gin"), Some("en4ble"))
        .unwrap();
    origem
        .set_credential_after_login(cisco.id, Some("show run"))
        .unwrap();
    let noc = origem.create_credential("NOC", "noc", Some("x")).unwrap();
    let fora = origem.create_login("Fora", "f", Some("f"), None).unwrap();

    // Só as escolhidas.
    let arquivo = origem
        .export_credentials(&[cisco.id, noc.id], "senha-do-arquivo")
        .unwrap();
    for segredo in ["l0gin", "en4ble", "cliente", "Cisco"] {
        assert!(
            !arquivo
                .windows(segredo.len())
                .any(|w| w == segredo.as_bytes()),
            "{segredo} legível no arquivo"
        );
    }

    let destino = memoria();
    destino.create_login("NOC", "outro", None, None).unwrap();
    assert!(
        destino
            .import_credentials(&arquivo, "senha-errada")
            .is_err()
    );
    assert!(
        destino.credentials().unwrap().len() == 1,
        "nada entra com senha errada"
    );

    let r = destino
        .import_credentials(&arquivo, "senha-do-arquivo")
        .unwrap();
    assert_eq!(r.created, vec!["Cisco".to_string()]);
    assert_eq!(r.existing, vec!["NOC".to_string()], "nada é sobrescrito");
    let nova = destino
        .credentials()
        .unwrap()
        .into_iter()
        .find(|c| c.name == "Cisco")
        .unwrap();
    assert!(nova.telnet);
    assert_eq!(nova.after_login.as_deref(), Some("show run"));
    assert_eq!(
        destino
            .credential_password(nova.id)
            .unwrap()
            .unwrap()
            .expose(),
        "l0gin"
    );
    assert_eq!(
        destino
            .credential_enable(nova.id)
            .unwrap()
            .unwrap()
            .expose(),
        "en4ble"
    );
    assert!(
        !destino
            .credentials()
            .unwrap()
            .iter()
            .any(|c| c.name == fora.name)
    );
    assert!(origem.export_credentials(&[], "senha-do-arquivo").is_err());
    assert!(origem.export_credentials(&[cisco.id], "curta").is_err());
}

#[test]
fn atalho_mostra_o_host_em_outra_pasta_sem_duplicar() {
    let store = memoria();
    let cidade = store.create_folder("CIDADE A", None).unwrap();
    let ts = store.create_folder("TS", None).unwrap();
    let mut novo = host("192.0.2.1", None);
    novo.folder_id = Some(cidade.id);
    let rt = store.create_host(&novo).unwrap();

    store.add_shortcut(ts.id, rt.id).unwrap();
    assert_eq!(
        store.shortcuts().unwrap(),
        vec![Shortcut {
            folder_id: ts.id,
            host_id: rt.id,
            position: None,
        }]
    );
    assert!(matches!(
        store.add_shortcut(ts.id, rt.id),
        Err(StoreError::Conflict(_))
    ));
    assert!(matches!(
        store.add_shortcut(cidade.id, rt.id),
        Err(StoreError::Conflict(_))
    ));
    assert!(store.add_shortcut(999, rt.id).is_err());
    assert!(matches!(
        store.add_shortcut(ts.id, 999),
        Err(StoreError::NotFound)
    ));
    assert_eq!(store.hosts().unwrap().len(), 1, "atalho não duplica o host");

    // Mover para a pasta do atalho: o atalho some.
    store.move_host(rt.id, Some(ts.id)).unwrap();
    assert!(store.shortcuts().unwrap().is_empty());

    // Apagar a pasta do atalho apaga só o atalho.
    store.add_shortcut(cidade.id, rt.id).unwrap();
    store.remove_shortcut(cidade.id, rt.id).unwrap();
    assert!(matches!(
        store.remove_shortcut(cidade.id, rt.id),
        Err(StoreError::NotFound)
    ));
    // Apagar a pasta que só tem atalhos: sai só o atalho.
    let so_atalhos = store.create_folder("SO ATALHOS", None).unwrap();
    store.add_shortcut(so_atalhos.id, rt.id).unwrap();
    store.delete_folder(so_atalhos.id).unwrap();
    assert!(store.shortcuts().unwrap().is_empty());
    assert!(store.host(rt.id).is_ok());

    store.add_shortcut(cidade.id, rt.id).unwrap();
    store.delete_host(rt.id).unwrap();
    assert!(store.shortcuts().unwrap().is_empty());
}

#[test]
fn login_publico_nunca_reaproveita_credencial_com_outra_senha() {
    let store = memoria();
    // Mesmo nome do login público, mas com a senha da empresa (ex.: importada ou editada).
    let falsa = store
        .create_login(
            "AT&T route server (rviews)",
            "rviews",
            Some("senha-da-empresa"),
            None,
        )
        .unwrap();
    store.add_public_routers().unwrap();
    let att = store
        .hosts()
        .unwrap()
        .into_iter()
        .find(|h| h.address == "route-server.ip.att.net")
        .unwrap();
    let usada = att.credential_id.unwrap();
    assert_ne!(usada, falsa.id);
    assert_eq!(
        store.credential_password(usada).unwrap().unwrap().expose(),
        "rviews"
    );
    assert_eq!(
        store.credential(usada).unwrap().name,
        "AT&T route server (rviews) 2"
    );
}

#[test]
fn roteadores_publicos_entram_uma_vez_e_aproveitam_o_que_ja_existe() {
    let store = memoria();
    let ja = store
        .ensure_host("route-views.rio.routeviews.org", 23, Protocol::Telnet)
        .unwrap();

    let r = store.add_public_routers().unwrap();
    assert_eq!(r.existing, 1);
    assert_eq!(r.shortcuts, 1, "o que já existia ganha atalho na pasta");
    assert!(r.created >= 10);
    let pasta = store
        .folders()
        .unwrap()
        .into_iter()
        .find(|f| f.name == TROUBLESHOOTING_FOLDER)
        .unwrap();
    assert_eq!(
        store.host(ja.id).unwrap().folder_id,
        None,
        "não move o que já existia"
    );

    let hosts = store.hosts().unwrap();
    assert!(
        hosts
            .iter()
            .all(|h| h.protocol == Protocol::Telnet && h.port == 23)
    );
    let att = hosts
        .iter()
        .find(|h| h.address == "route-server.ip.att.net")
        .unwrap();
    assert_eq!(att.folder_id, Some(pasta.id));
    let login = store.credential(att.credential_id.unwrap()).unwrap();
    assert!(login.telnet && login.username == "rviews");

    // De novo: nada duplica.
    let de_novo = store.add_public_routers().unwrap();
    assert_eq!(de_novo.created, 0);
    assert_eq!(store.hosts().unwrap().len(), hosts.len());
    assert_eq!(store.credentials().unwrap().len(), 2);
}

#[test]
fn ordem_arrastada_fica_salva_e_so_vale_na_propria_pasta() {
    let store = memoria();
    let pasta = store.create_folder("A", None).unwrap();
    let outra = store.create_folder("B", None).unwrap();
    let sub = store.create_folder("SUB", Some(pasta.id)).unwrap();
    let mut novo = host("192.0.2.1", None);
    novo.folder_id = Some(pasta.id);
    let h1 = store.create_host(&novo).unwrap();
    let mut novo = host("192.0.2.2", None);
    novo.folder_id = Some(outra.id);
    let h2 = store.create_host(&novo).unwrap();
    store.add_shortcut(pasta.id, h2.id).unwrap();

    // Atalho primeiro, depois o host.
    store
        .reorder(
            Some(pasta.id),
            &[OrderItem::Shortcut(h2.id), OrderItem::Host(h1.id)],
        )
        .unwrap();
    assert_eq!(store.shortcuts().unwrap()[0].position, Some(0));
    assert_eq!(store.host(h1.id).unwrap().position, Some(1));
    store
        .reorder(
            None,
            &[OrderItem::Folder(outra.id), OrderItem::Folder(pasta.id)],
        )
        .unwrap();
    let pos = |id| {
        store
            .folders()
            .unwrap()
            .iter()
            .find(|f| f.id == id)
            .unwrap()
            .position
    };
    assert_eq!(pos(outra.id), Some(0));

    // Item de outra pasta: nada muda.
    assert!(
        store
            .reorder(
                Some(pasta.id),
                &[OrderItem::Host(h1.id), OrderItem::Host(h2.id)]
            )
            .is_err()
    );
    assert_eq!(store.host(h1.id).unwrap().position, Some(1));
    assert!(store.reorder(None, &[OrderItem::Folder(sub.id)]).is_err());
    assert!(store.reorder(Some(pasta.id), &[]).is_err());
    assert!(
        store
            .reorder(
                Some(pasta.id),
                &[OrderItem::Host(h1.id), OrderItem::Host(h1.id)]
            )
            .is_err()
    );

    // Mudou de pasta: vai para o fim da nova.
    store.move_host(h1.id, Some(outra.id)).unwrap();
    assert_eq!(store.host(h1.id).unwrap().position, None);
}

#[test]
fn grupos_organizam_logins_e_a_copia_leva_as_senhas_sem_passar_pela_tela() {
    let store = memoria();
    let olt = store.create_credential_group("OLT").unwrap();
    assert!(
        store.create_credential_group("olt").is_err(),
        "nome repetido"
    );
    assert!(store.create_credential_group("  ").is_err());

    let cisco = store
        .create_grouped_login(
            "Cisco",
            "noc",
            Some("l0gin"),
            Some("en4ble"),
            Some("show run"),
            None,
        )
        .unwrap();
    assert_eq!(cisco.after_login.as_deref(), Some("show run"));

    // Cópia para o grupo OLT, sem o comando: mesmas senhas, outro nome.
    let copia = store
        .duplicate_credential(cisco.id, "OLT Huawei", Some(olt.id), None)
        .unwrap();
    assert_eq!(copia.username, "noc");
    assert_eq!(copia.group_id, Some(olt.id));
    assert_eq!(copia.after_login, None);
    assert!(copia.telnet);
    assert_eq!(
        store
            .credential_password(copia.id)
            .unwrap()
            .unwrap()
            .expose(),
        "l0gin"
    );
    assert_eq!(
        store.credential_enable(copia.id).unwrap().unwrap().expose(),
        "en4ble"
    );
    // Cópias independentes: trocar a senha de uma não mexe na outra.
    store.set_credential_password(copia.id, "outra").unwrap();
    assert_eq!(
        store
            .credential_password(cisco.id)
            .unwrap()
            .unwrap()
            .expose(),
        "l0gin"
    );
    assert!(
        store
            .duplicate_credential(cisco.id, "Cisco", None, None)
            .is_err(),
        "nome repetido"
    );
    assert!(
        store
            .duplicate_credential(cisco.id, "Outra", None, Some("reload"))
            .is_err(),
        "comando que não é só leitura"
    );

    // Mover entre grupos; grupo inexistente é recusado.
    store.set_credential_group(cisco.id, Some(olt.id)).unwrap();
    assert!(store.set_credential_group(cisco.id, Some(9999)).is_err());

    // Apagar o grupo não apaga os logins: ficam sem grupo, com as senhas.
    store.rename_credential_group(olt.id, "OLT Huawei").unwrap();
    assert_eq!(store.credential_groups().unwrap()[0].name, "OLT Huawei");
    store.delete_credential_group(olt.id).unwrap();
    assert!(store.credential_groups().unwrap().is_empty());
    let logins = store.credentials().unwrap();
    assert_eq!(logins.len(), 2);
    assert!(logins.iter().all(|c| c.group_id.is_none()));
    assert!(store.credential_password(copia.id).unwrap().is_some());
}

#[test]
fn grupo_vai_junto_no_arquivo_de_credenciais() {
    let origem = memoria();
    let olt = origem.create_credential_group("OLT").unwrap();
    let c = origem
        .create_grouped_login("OLT Huawei", "noc", Some("s3nha"), None, None, Some(olt.id))
        .unwrap();
    let sem = origem
        .create_login("Sem grupo", "x", Some("y"), None)
        .unwrap();
    let arquivo = origem
        .export_credentials(&[c.id, sem.id], "senha-do-arquivo")
        .unwrap();

    let destino = memoria();
    // Grupo com o mesmo nome (outra grafia) é reaproveitado.
    let ja = destino.create_credential_group("olt").unwrap();
    let r = destino
        .import_credentials(&arquivo, "senha-do-arquivo")
        .unwrap();
    assert_eq!(r.created.len(), 2);
    assert_eq!(destino.credential_groups().unwrap().len(), 1);
    let logins = destino.credentials().unwrap();
    let huawei = logins.iter().find(|l| l.name == "OLT Huawei").unwrap();
    assert_eq!(huawei.group_id, Some(ja.id));
    let solto = logins.iter().find(|l| l.name == "Sem grupo").unwrap();
    assert_eq!(solto.group_id, None);
}

#[test]
fn comando_de_depois_so_leitura_de_verdade() {
    use rumvex_store::after_login_command;
    for ok in [
        "admin display-config",
        "show running-config",
        "sh run | i hostname",
        "show run | section interface",
        "display current-configuration | include sysname",
        "dis cur | no-more",
        "show interface gi0/1",
        "terminal length 0",
        "/export terse",
    ] {
        assert!(after_login_command(ok).is_ok(), "{ok}");
    }
    for bad in [
        "admin save",
        "admin display-config > cf3:x",
        "show running-config | redirect flash:x",
        "show run | tee flash:x",
        "show run | append flash:x",
        "show run > bootflash:x",
        "sh -c 'rm -rf ~'",
        "sh script.sh",
        "sh /tmp/x",
        "show $(reboot)",
        "show `id`",
        "show run | ",
        "show run & reload",
        "export file=x",
    ] {
        assert!(after_login_command(bad).is_err(), "{bad}");
    }
}

#[test]
fn login_por_chave_nao_se_mistura_com_login_por_senha() {
    let store = memoria();
    let host = |ip| store.ensure_host(ip, 22, Protocol::Ssh).unwrap().id;
    let (a, b, c) = (host("192.0.2.1"), host("192.0.2.2"), host("192.0.2.3"));
    let arquivo = r"C:\chaves\id_noc";

    let chave = store
        .remember_key_login(a, "noc", arquivo, Some("senha-da-chave"))
        .unwrap();
    assert_eq!(chave.name, "noc (id_noc)");
    // Mesmo usuário e arquivo em outro host: a mesma credencial, e a senha salva continua.
    let de_novo = store.remember_key_login(b, "noc", arquivo, None).unwrap();
    assert_eq!(de_novo.id, chave.id);
    let salva = store.credential_key_passphrase(chave.id).unwrap().unwrap();
    assert_eq!(salva.expose(), "senha-da-chave");
    assert!(senha_de(&store, chave.id).is_none());

    // Login por senha com o mesmo usuário: credencial própria, nunca a da chave.
    let senha = store.remember_login(c, "noc", "outra", true).unwrap();
    let senha = senha.unwrap();
    assert_ne!(senha.id, chave.id);
    let trocou = store.remember_login(a, "noc", "outra", false).unwrap();
    assert_eq!(trocou.unwrap().id, senha.id);
    assert!(senha_de(&store, chave.id).is_none());

    let copia = store
        .duplicate_credential(chave.id, "copia", None, None)
        .unwrap();
    assert_eq!(copia.key_path.as_deref(), Some(arquivo));
    // Sem a chave, chegaria no outro computador como um login vazio.
    assert!(matches!(
        store.export_credentials(&[senha.id, chave.id], "senha-do-arquivo"),
        Err(StoreError::Conflict(_))
    ));
    assert!(store.credential_key_passphrase(copia.id).unwrap().is_some());
}

#[test]
fn apagar_credencial_por_chave_limpa_o_cofre() {
    let store = memoria();
    let host = store.ensure_host("192.0.2.1", 22, Protocol::Ssh).unwrap();
    let c = store
        .remember_key_login(host.id, "noc", "/chaves/id", Some("x"))
        .unwrap();
    store.delete_credential(c.id).unwrap();
    assert!(store.credentials().unwrap().is_empty());
    assert!(store.host(host.id).unwrap().credential_id.is_none());
    for ruim in ["", "a\nb", &"x".repeat(1025)] {
        assert!(
            store
                .remember_key_login(host.id, "noc", ruim, None)
                .is_err()
        );
    }
}
