//! Roteadores públicos para troubleshooting de destino: route servers e coletores BGP que
//! aceitam Telnet (`show ip bgp <destino>` mostra como a internet vê um prefixo).
//!
//! Lista conferida em 2026-12-17 (conexão TCP na porta 23 e texto de boas-vindas de cada um).
//! Só entram servidores que respondem e cujo login é público (publicado pelo próprio servidor).

use crate::error::{Result, StoreError};
use crate::model::{Id, NewHost, Protocol};
use crate::store::Store;

/// Pasta criada na raiz.
pub const TROUBLESHOOTING_FOLDER: &str = "TROUBLESHOOTING DESTINO";

/// Login público pedido por alguns servidores.
#[derive(Clone, Copy)]
enum PublicLogin {
    /// RouteViews Oregon: usuário `rviews`, sem senha ("To login, use the username rviews").
    RouteViews,
    /// AT&T: `rviews`/`rviews` ("Log in with username 'rviews', password 'rviews'").
    Att,
}

impl PublicLogin {
    fn name(self) -> &'static str {
        match self {
            Self::RouteViews => "RouteViews (rviews)",
            Self::Att => "AT&T route server (rviews)",
        }
    }

    /// A senha da AT&T é pública: o próprio servidor a mostra antes do login.
    fn password(self) -> Option<&'static str> {
        match self {
            Self::RouteViews => None,
            Self::Att => Some("rviews"),
        }
    }
}

struct PublicRouter {
    name: &'static str,
    address: &'static str,
    login: Option<PublicLogin>,
}

const ROUTERS: &[PublicRouter] = &[
    PublicRouter {
        name: "RouteViews Rio de Janeiro",
        address: "route-views.rio.routeviews.org",
        login: None,
    },
    PublicRouter {
        name: "RouteViews Fortaleza",
        address: "route-views.fortaleza.routeviews.org",
        login: None,
    },
    PublicRouter {
        name: "RouteViews Oregon",
        address: "route-views.routeviews.org",
        login: Some(PublicLogin::RouteViews),
    },
    PublicRouter {
        name: "RouteViews 2 (Oregon)",
        address: "route-views2.routeviews.org",
        login: None,
    },
    PublicRouter {
        name: "RouteViews Chicago",
        address: "route-views.chicago.routeviews.org",
        login: None,
    },
    PublicRouter {
        name: "RouteViews Equinix Ashburn",
        address: "route-views.eqix.routeviews.org",
        login: None,
    },
    PublicRouter {
        name: "RouteViews LINX Londres",
        address: "route-views.linx.routeviews.org",
        login: None,
    },
    PublicRouter {
        name: "RouteViews NAPAfrica",
        address: "route-views.napafrica.routeviews.org",
        login: None,
    },
    PublicRouter {
        name: "RouteViews WIDE Tóquio",
        address: "route-views.wide.routeviews.org",
        login: None,
    },
    PublicRouter {
        name: "RouteViews Singapura",
        address: "route-views.sg.routeviews.org",
        login: None,
    },
    PublicRouter {
        name: "RouteViews Sydney",
        address: "route-views.sydney.routeviews.org",
        login: None,
    },
    PublicRouter {
        name: "AT&T route server",
        address: "route-server.ip.att.net",
        login: Some(PublicLogin::Att),
    },
];

const TELNET_PORT: u16 = 23;
const PUBLIC_USER: &str = "rviews";
const MAX_NAME_TRIES: u32 = 20;

/// O que [`Store::add_public_routers`] fez.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PublicRoutersReport {
    /// A pasta TROUBLESHOOTING DESTINO.
    pub folder_id: Id,
    /// Hosts novos na pasta.
    pub created: usize,
    /// Já estavam salvos: ficaram como estavam (ganham atalho se estão em outra pasta).
    pub existing: usize,
    pub shortcuts: usize,
}

impl Store {
    /// Cria (ou completa) a pasta `TROUBLESHOOTING DESTINO` com os roteadores públicos. Pode rodar
    /// de novo: nada é duplicado nem alterado.
    pub fn add_public_routers(&self) -> Result<PublicRoutersReport> {
        let folder = self.troubleshooting_folder()?;
        let mut report = PublicRoutersReport {
            folder_id: folder,
            ..PublicRoutersReport::default()
        };
        let hosts = self.hosts()?;
        for router in ROUTERS {
            let saved = hosts.iter().find(|h| {
                h.address.eq_ignore_ascii_case(router.address)
                    && h.port == TELNET_PORT
                    && h.protocol == Protocol::Telnet
            });
            if let Some(host) = saved {
                report.existing += 1;
                if host.folder_id != Some(folder) {
                    match self.add_shortcut(folder, host.id) {
                        Ok(()) => report.shortcuts += 1,
                        Err(StoreError::Conflict(_)) => {}
                        Err(e) => return Err(e),
                    }
                }
                continue;
            }
            let credential_id = router.login.map(|l| self.public_login(l)).transpose()?;
            self.create_host(&NewHost {
                address: router.address,
                port: TELNET_PORT,
                protocol: Protocol::Telnet,
                credential_id,
                folder_id: Some(folder),
                description: Some(router.name),
            })?;
            report.created += 1;
        }
        Ok(report)
    }

    /// Pasta na raiz com esse nome (sem diferenciar maiúsculas), criada se faltar.
    fn troubleshooting_folder(&self) -> Result<Id> {
        let existing = self.folders()?.into_iter().find(|f| {
            f.parent_id.is_none() && f.name.to_lowercase() == TROUBLESHOOTING_FOLDER.to_lowercase()
        });
        match existing {
            Some(folder) => Ok(folder.id),
            None => Ok(self.create_folder(TROUBLESHOOTING_FOLDER, None)?.id),
        }
    }

    /// Login público, criado na primeira vez (já liberado para o Telnet). Só reaproveita uma
    /// credencial que seja **exatamente** a pública (usuário, Telnet e senha): uma com o mesmo
    /// nome e outra senha (editada, importada) nunca vai para um servidor de terceiros.
    fn public_login(&self, login: PublicLogin) -> Result<Id> {
        let mut taken = Vec::new();
        for saved in self.credentials()? {
            if !saved.name.starts_with(login.name()) {
                continue;
            }
            let password = self.credential_password(saved.id)?;
            let same_password = password.as_ref().map(|p| p.expose()) == login.password();
            if saved.username == PUBLIC_USER && saved.telnet && same_password {
                return Ok(saved.id);
            }
            taken.push(saved.name);
        }
        // Nome livre: "AT&T route server (rviews)", depois "… 2", "… 3".
        let name = (1..=MAX_NAME_TRIES)
            .map(|n| match n {
                1 => login.name().to_owned(),
                n => format!("{} {n}", login.name()),
            })
            .find(|name| !taken.contains(name))
            .ok_or(StoreError::Conflict("nomes de login público esgotados"))?;
        Ok(self
            .create_login(&name, PUBLIC_USER, login.password(), None)?
            .id)
    }
}
