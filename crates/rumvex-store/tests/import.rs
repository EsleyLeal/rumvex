//! Importação de hosts por CSV. Só dados fictícios (faixas de documentação, RFC 5737).
#![allow(clippy::unwrap_used, clippy::expect_used)]

use rumvex_store::{
    DescriptionSource, ImportIssue, MAX_IMPORT_BYTES, MemorySecretStore, Protocol, Store,
    StoreError,
};

const CSV: &str = "pasta;nome;endereco;porta;protocolo;sistema;revisar\r\n\
    AA/CIDADE UM;RTR-LAB-11;192.0.2.1;22;ssh;vrp;\r\n\
    AA/CIDADE UM;SW-LAB-11;192.0.2.2;23;telnet;xos;\r\n\
    AA/SÃO DOIS;RTR-LAB-12;192.0.2.3;;;vrp;\r\n\
    ;;192.0.2.4;;telnet;;\r\n";

fn store() -> Store {
    Store::open_in_memory(Box::new(MemorySecretStore::new())).unwrap()
}

#[test]
fn previa_nao_grava_e_bate_com_a_importacao() {
    let s = store();
    let previa = s.preview_import(CSV).unwrap();
    assert!(s.hosts().unwrap().is_empty());
    assert!(s.folders().unwrap().is_empty());
    assert_eq!(previa.created, 4);
    assert_eq!(previa.telnet, 2);
    assert_eq!(previa.folders_created, 3);
    assert!(previa.issues.is_empty());

    assert_eq!(s.import_hosts(CSV).unwrap(), previa);
    assert_eq!(s.hosts().unwrap().len(), 4);

    let pastas = s.folders().unwrap();
    let uf = pastas.iter().find(|f| f.name == "AA").unwrap();
    let cidade = pastas.iter().find(|f| f.name == "SÃO DOIS").unwrap();
    assert_eq!(cidade.parent_id, Some(uf.id));
    let h = s
        .find_host("192.0.2.3", 22, Protocol::Ssh)
        .unwrap()
        .unwrap();
    assert_eq!(h.folder_id, Some(cidade.id));
    assert_eq!(h.description.as_deref(), Some("RTR-LAB-12"));
    assert_eq!(h.description_source, Some(DescriptionSource::Manual));
    assert_eq!(h.credential_id, None);
    // Sem pasta, nome nem porta: raiz, sem nome, porta padrão do protocolo.
    let h = s
        .find_host("192.0.2.4", 23, Protocol::Telnet)
        .unwrap()
        .unwrap();
    assert_eq!((h.folder_id, h.description), (None, None));
}

#[test]
fn importar_de_novo_nao_muda_nada() {
    let s = store();
    s.import_hosts(CSV).unwrap();
    let antes = (s.hosts().unwrap(), s.folders().unwrap());
    let r = s.import_hosts(CSV).unwrap();
    assert_eq!((r.created, r.existing, r.folders_created), (0, 4, 0));
    assert_eq!((s.hosts().unwrap(), s.folders().unwrap()), antes);
}

#[test]
fn host_existente_fica_como_esta_e_pasta_existente_e_reaproveitada() {
    let s = store();
    let minha = s.create_folder("Minha", None).unwrap();
    let uf = s.create_folder("aa", None).unwrap();
    let h = s.ensure_host("192.0.2.1", 22, Protocol::Ssh).unwrap();
    s.move_host(h.id, Some(minha.id)).unwrap();
    s.set_description(h.id, Some("meu nome")).unwrap();
    let antes = s.host(h.id).unwrap();

    let r = s.import_hosts(CSV).unwrap();
    assert_eq!((r.created, r.existing, r.folders_created), (3, 1, 2));
    assert_eq!(s.host(h.id).unwrap(), antes);
    let pastas = s.folders().unwrap();
    let cidade = pastas.iter().find(|f| f.name == "CIDADE UM").unwrap();
    assert_eq!(cidade.parent_id, Some(uf.id), "maiúsculas não duplicam");
}

#[test]
fn linha_com_erro_e_pulada_e_informada() {
    let s = store();
    let csv = "endereco,nome,porta,protocolo,pasta\n\
        192.0.2.1,ok,,,\n\
        -oProxyCommand=x,,,,\n\
        192.0.2.3,,0,,\n\
        192.0.2.4,,99999,,\n\
        192.0.2.5,,,rdp,\n\
        192.0.2.6,a\u{202E}b,,,\n\
        192.0.2.7,,,,A//B\n\
        192.0.2.8,,,,1/2/3/4/5/6/7/8/9/10/11\n\
        192.0.2.1,outro,,,\n\
        010.0.0.1,,,,\n\
        1100100100,,,,\n\
        192.0.2.11,,23,,\n";
    let r = s.import_hosts(csv).unwrap();
    // Porta 23 sem protocolo = Telnet.
    assert_eq!((r.created, r.telnet), (2, 1));
    let issue = |line, reason| ImportIssue { line, reason };
    assert_eq!(
        r.issues,
        [
            issue(3, "endereço inválido"),
            issue(4, "porta inválida"),
            issue(5, "porta inválida"),
            issue(6, "protocolo inválido (use ssh ou telnet)"),
            issue(7, "nome inválido"),
            issue(8, "pasta inválida"),
            issue(9, "pasta com níveis demais (máximo 10)"),
            issue(10, "endereço repetido no arquivo"),
            issue(11, "endereço inválido"),
            issue(12, "endereço inválido"),
        ]
    );
    assert!(s.folders().unwrap().is_empty());
}

#[test]
fn arquivo_invalido_ou_com_senha_e_recusado_sem_gravar() {
    let s = store();
    let grande = "x".repeat(MAX_IMPORT_BYTES + 1);
    let linhas = format!("ip\n{}", "192.0.2.1\n".repeat(5001));
    for csv in [
        "",
        "nome;pasta\na;b",
        "ip;endereco\n192.0.2.1;192.0.2.1",
        "endereco;Senha\n192.0.2.1;segredo",
        "endereco;Password SSH\n192.0.2.1;segredo",
        "endereco;enable secret\n192.0.2.1;segredo",
        "endereco\n\"192.0.2.1",
        &grande,
        &linhas,
    ] {
        let erro = s.import_hosts(csv).unwrap_err();
        assert!(matches!(erro, StoreError::Invalid(_)));
        assert!(!erro.to_string().contains("segredo"));
    }
    assert!(s.hosts().unwrap().is_empty());
}

#[test]
fn exportar_e_importar_em_outro_computador_da_o_mesmo_resultado() {
    let s = store();
    s.import_hosts(CSV).unwrap();
    let uf = s.create_folder("=SOMA(A1)", None).unwrap();
    let sub = s.create_folder("N/O; \"x\"", Some(uf.id)).unwrap();
    let h = s.ensure_host("192.0.2.50", 2222, Protocol::Ssh).unwrap();
    s.move_host(h.id, Some(sub.id)).unwrap();
    s.set_description(h.id, Some("@cliente; \"um\"")).unwrap();
    s.remember_login(h.id, "usuario-secreto", "senha-secreta", true)
        .unwrap();

    let (csv, total) = s.export_hosts().unwrap();
    assert_eq!(total, 5);
    assert!(!csv.contains("secret"), "sem usuário nem senha");
    assert!(csv.contains("'=SOMA"), "fórmula neutralizada: {csv}");

    let novo = store();
    let r = novo.import_hosts(&csv).unwrap();
    assert_eq!((r.created, r.telnet, r.issues.len()), (5, 2, 0));
    let h = novo
        .find_host("192.0.2.50", 2222, Protocol::Ssh)
        .unwrap()
        .unwrap();
    assert_eq!(h.description.as_deref(), Some("@cliente; \"um\""));
    assert_eq!(h.credential_id, None);
    assert!(
        novo.folders()
            .unwrap()
            .iter()
            .any(|f| f.name == "=SOMA(A1)")
    );
    assert!(
        novo.folders()
            .unwrap()
            .iter()
            .any(|f| f.name == "N-O; \"x\"")
    );
    // Exportar de novo dá o mesmo arquivo.
    assert_eq!(novo.export_hosts().unwrap().1, 5);
}

#[test]
fn exportar_pasta_funda_demais_da_erro_em_vez_de_perder_o_caminho() {
    let s = store();
    let mut pai = None;
    for n in 1..=11 {
        pai = Some(s.create_folder(&format!("N{n}"), pai).unwrap().id);
    }
    let h = s.ensure_host("192.0.2.1", 22, Protocol::Ssh).unwrap();
    s.move_host(h.id, pai).unwrap();
    assert!(matches!(s.export_hosts(), Err(StoreError::Conflict(_))));
}

#[test]
fn atalhos_vao_e_voltam_no_csv() {
    let s = store();
    s.import_hosts(CSV).unwrap();
    let ts = s.create_folder("TROUBLESHOOTING DESTINO", None).unwrap();
    let rt = s
        .find_host("192.0.2.1", 22, Protocol::Ssh)
        .unwrap()
        .unwrap();
    s.add_shortcut(ts.id, rt.id).unwrap();
    let (csv, _) = s.export_hosts().unwrap();
    assert!(csv.contains(";atalhos\r\n") && csv.contains(";TROUBLESHOOTING DESTINO\r\n"));

    let novo = store();
    let r = novo.import_hosts(&csv).unwrap();
    assert_eq!((r.created, r.shortcuts), (4, 1));
    assert_eq!(novo.shortcuts().unwrap().len(), 1);
    // De novo: nada duplica.
    assert_eq!(novo.import_hosts(&csv).unwrap().shortcuts, 0);

    // Host já cadastrado ganha o atalho que falta; a pasta dele não conta.
    let extra = "endereco;porta;pasta;atalhos\n192.0.2.1;22;;AA/CIDADE UM | OUTRA/SUB\n";
    let r = novo.import_hosts(extra).unwrap();
    assert_eq!((r.existing, r.shortcuts), (1, 1));
    assert!(
        novo.import_hosts("endereco;atalhos\n192.0.2.9;A/B/C/D/E/F/G/H/I/J/K\n")
            .unwrap()
            .issues
            .len()
            == 1
    );
}
