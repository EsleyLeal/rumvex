/**
 * Biblioteca de comandos por fabricante e por intenção ("o que eu quero ver").
 *
 * PROTÓTIPO: os comandos são um rascunho e ainda precisam ser conferidos na documentação oficial
 * de cada fabricante e em equipamento real. Só comandos que **mostram** (nada que altera).
 * Fontes dos fabricantes somados em 2026-12-22: `docs/dev/fabricantes.md`.
 * Genérico para qualquer provedor: nada de nome de empresa, VRF, AS ou topologia.
 */

export type LibraryVendor =
  | "cisco-ios"
  | "cisco-iosxr"
  | "huawei-vrp"
  | "juniper-junos"
  | "extreme-exos"
  | "mikrotik"
  | "huawei-olt"
  | "edgeos"
  | "fortinet"
  | "nokia-sros"
  | "datacom"
  | "intelbras"
  | "intelbras-22"
  | "intelbras-8820i"
  | "intelbras-g16"
  | "zte-olt"
  | "fiberhome";

export const VENDOR_LABELS: Record<LibraryVendor, string> = {
  "cisco-ios": "Cisco IOS / IOS-XE",
  "cisco-iosxr": "Cisco IOS-XR",
  "huawei-vrp": "Huawei VRP",
  "juniper-junos": "Juniper Junos",
  "extreme-exos": "Extreme EXOS",
  mikrotik: "MikroTik RouterOS",
  "huawei-olt": "Huawei OLT (MA56xx/MA58xx)",
  edgeos: "Ubiquiti EdgeOS / VyOS",
  fortinet: "Fortinet FortiOS",
  "nokia-sros": "Nokia SR OS",
  datacom: "Datacom DmOS",
  intelbras: "Intelbras (SG 2404, SG 5204, S-Series)",
  "intelbras-22": "Intelbras versão 2.2.0 (SG 1002 MR L2+, SF 2622)",
  "intelbras-8820i": "Intelbras OLT 8820i",
  "intelbras-g16": "Intelbras OLT G16",
  "zte-olt": "ZTE OLT (C300/C320)",
  fiberhome: "Fiberhome OLT (AN5516)",
};

/** Etapas do troubleshooting, na ordem em que normalmente se investiga. */
export type Step =
  "localizar" | "alcance" | "porta" | "camada2" | "roteamento" | "historico" | "olt";

export const STEP_LABELS: Record<Step, string> = {
  localizar: "1. Localizar o circuito",
  alcance: "2. Alcance (pinga? por onde vai?)",
  porta: "3. Porta e física",
  camada2: "4. Camada 2 (VLAN, MAC, ARP)",
  roteamento: "5. Roteamento (BGP, OSPF, MPLS)",
  historico: "6. Histórico (logs, uptime, mudanças)",
  olt: "OLT e ONU",
};

export const STEPS = Object.keys(STEP_LABELS) as Step[];

/** Campo a preencher no comando, escrito como `{nome}`. */
export interface CommandField {
  name: string;
  label: string;
  example: string;
}

export interface VendorCommand {
  /** Comando com `{campo}` onde entra o valor digitado. */
  command: string;
  /** Observação só deste fabricante (ex.: versão do sistema, onde rodar). */
  note?: string;
}

export interface CommandIntent {
  id: string;
  step: Step;
  title: string;
  /** O que mostra e quando usar. */
  explain: string;
  /** Como ler a saída (opcional). */
  read?: string;
  /** Palavras para a busca, além do título. */
  keywords: string[];
  fields?: CommandField[];
  commands: Partial<Record<LibraryVendor, VendorCommand>>;
}

const PORTA: CommandField = {
  name: "porta",
  label: "Porta / interface",
  example: "GigabitEthernet0/0/1",
};
const TEXTO: CommandField = {
  name: "texto",
  label: "Texto (cliente, VLAN, IP…)",
  example: "CLIENTE-X",
};
const VLAN: CommandField = { name: "vlan", label: "VLAN", example: "100" };
const IP: CommandField = { name: "ip", label: "IP de destino", example: "192.0.2.10" };
const VRF: CommandField = { name: "vrf", label: "VRF / instância", example: "MGMT" };
const ORIGEM: CommandField = { name: "origem", label: "IP de origem", example: "192.0.2.1" };
const VIZINHO: CommandField = {
  name: "vizinho",
  label: "IP do vizinho BGP",
  example: "198.51.100.2",
};
const SERVICO: CommandField = {
  name: "servico",
  label: "Nome da VSI / instância L2",
  example: "VSI-CLIENTE",
};
const PLACA: CommandField = { name: "placa", label: "Placa (slot)", example: "11" };
const PON: CommandField = { name: "pon", label: "PON", example: "3" };
const ONT: CommandField = { name: "ont", label: "ID da ONT", example: "5" };
const SN: CommandField = { name: "sn", label: "Serial da ONT", example: "485754430000ABCD" };

export const LIBRARY: CommandIntent[] = [
  // ------------------------------------------------------------------ 1. localizar
  {
    id: "interfaces-descricao",
    step: "localizar",
    title: "Achar interface pela descrição",
    explain:
      "Procura o texto na descrição das interfaces. Primeiro passo para achar o circuito de um cliente.",
    keywords: ["descrição", "description", "circuito", "cliente", "procurar", "achar", "localizar"],
    fields: [TEXTO],
    commands: {
      "cisco-ios": { command: "show interfaces description | include {texto}" },
      "cisco-iosxr": { command: "show interfaces description | include {texto}" },
      "huawei-vrp": { command: "display interface description | include {texto}" },
      "juniper-junos": { command: "show interfaces descriptions | match {texto}" },
      "extreme-exos": { command: "show ports description | include {texto}" },
      mikrotik: { command: '/interface print where comment~"{texto}"' },
      edgeos: { command: "show interfaces | match {texto}" },
      "nokia-sros": { command: "show port description | match {texto}" },
    },
  },
  {
    id: "config-procurar",
    step: "localizar",
    title: "Procurar na configuração",
    explain:
      "Procura um texto (IP, VLAN, nome) em toda a configuração. Serve para achar a rota estática de um IP, a interface de uma VLAN etc.",
    keywords: [
      "configuração",
      "config",
      "running",
      "procurar",
      "include",
      "match",
      "rota estática",
      "ip",
    ],
    fields: [TEXTO],
    commands: {
      "cisco-ios": { command: "show running-config | include {texto}" },
      "cisco-iosxr": { command: "show running-config | include {texto}" },
      "huawei-vrp": { command: "display current-configuration | include {texto}" },
      "juniper-junos": { command: "show configuration | display set | match {texto}" },
      "extreme-exos": { command: "show configuration | include {texto}" },
      edgeos: { command: "show configuration commands | match {texto}" },
      fortinet: { command: "show | grep {texto}" },
      "nokia-sros": { command: "admin display-config | match {texto}" },
      datacom: { command: "show running-config | include {texto}" },
      intelbras: { command: "show running-config", note: "Mostra a configuração inteira." },
      "zte-olt": { command: "show running-config | include {texto}" },
      "intelbras-22": { command: "show running-config", note: "Mostra a configuração inteira." },
    },
  },
  {
    id: "config-interface",
    step: "localizar",
    title: "Ver configuração de uma interface",
    explain: "Mostra só a configuração da interface: descrição, VLAN, IP, VRF, limite de banda.",
    keywords: ["configuração", "interface", "subinterface", "bdi", "bundle", "vlanif", "unit"],
    fields: [PORTA],
    commands: {
      "cisco-ios": { command: "show running-config interface {porta}" },
      "cisco-iosxr": { command: "show running-config interface {porta}" },
      "huawei-vrp": { command: "display current-configuration interface {porta}" },
      "juniper-junos": { command: "show configuration interfaces {porta} | display set" },
      "extreme-exos": { command: "show ports {porta} configuration no-refresh" },
      mikrotik: { command: '/interface print detail where name="{porta}"' },
      "intelbras-22": {
        command: "show running-config interface {porta}",
        note: "Porta como GigaEthernet 0/1.",
      },
    },
  },
  // ------------------------------------------------------------------ 2. alcance
  {
    id: "ping",
    step: "alcance",
    title: "Pingar um IP",
    explain: "Testa se o IP responde a partir deste equipamento (tabela de rotas global).",
    read: "Sem resposta não prova queda: o destino pode bloquear ICMP. Compare com a rota e com o ARP.",
    keywords: ["ping", "pinga", "alcance", "responde", "icmp", "teste"],
    fields: [IP],
    commands: {
      "cisco-ios": { command: "ping {ip}" },
      "cisco-iosxr": { command: "ping {ip}" },
      "huawei-vrp": { command: "ping {ip}" },
      "juniper-junos": { command: "ping {ip} count 5" },
      "extreme-exos": { command: "ping {ip}" },
      mikrotik: { command: "/ping {ip} count=5" },
      edgeos: { command: "ping {ip}", note: "Não para sozinho: aperte Ctrl+C." },
      fortinet: { command: "execute ping {ip}" },
      "nokia-sros": { command: "ping {ip}" },
      datacom: { command: "ping {ip}" },
      intelbras: { command: "ping {ip}" },
      "intelbras-22": { command: "ping {ip}" },
    },
  },
  {
    id: "ping-vrf",
    step: "alcance",
    title: "Pingar dentro de uma VRF (ex.: bater gerência)",
    explain:
      "Ping usando a tabela de uma VRF e, quando dá, um IP de origem. É o teste de 'bater a gerência' ou a ponta do cliente numa VPN.",
    read: "Use como origem o IP do próprio equipamento naquela VRF; sem origem, o ping pode sair por outro IP e voltar por outro caminho.",
    keywords: [
      "ping",
      "vrf",
      "gerência",
      "gerencia",
      "vpn-instance",
      "routing-instance",
      "origem",
      "source",
      "bater",
    ],
    fields: [VRF, ORIGEM, IP],
    commands: {
      "cisco-ios": { command: "ping vrf {vrf} {ip} source {origem}" },
      "cisco-iosxr": { command: "ping vrf {vrf} {ip} source {origem}" },
      "huawei-vrp": { command: "ping -vpn-instance {vrf} -a {origem} {ip}" },
      "juniper-junos": { command: "ping routing-instance {vrf} source {origem} {ip} count 5" },
      "extreme-exos": {
        command: "ping vr {vrf} {ip}",
        note: "No EXOS a VRF é um 'virtual router' (vr).",
      },
      mikrotik: { command: "/ping {ip} routing-table={vrf} src-address={origem} count=5" },
    },
  },
  {
    id: "traceroute-vrf",
    step: "alcance",
    title: "Traceroute dentro de uma VRF",
    explain: "Mostra salto a salto por onde o tráfego vai dentro da VRF, para ver onde para.",
    keywords: ["traceroute", "tracert", "trace", "salto", "caminho", "vrf"],
    fields: [VRF, IP],
    commands: {
      "cisco-ios": { command: "traceroute vrf {vrf} {ip}" },
      "cisco-iosxr": { command: "traceroute vrf {vrf} {ip}" },
      "huawei-vrp": { command: "tracert -vpn-instance {vrf} {ip}" },
      "juniper-junos": { command: "traceroute routing-instance {vrf} {ip}" },
      "extreme-exos": { command: "traceroute vr {vrf} {ip}" },
    },
  },
  {
    id: "rota",
    step: "alcance",
    title: "Ver rota para um IP",
    explain:
      "Mostra por onde o equipamento manda o tráfego para o IP (próximo salto e interface), na tabela global.",
    keywords: ["rota", "route", "roteamento", "routing", "destino", "next-hop", "salto"],
    fields: [IP],
    commands: {
      "cisco-ios": { command: "show ip route {ip}" },
      "cisco-iosxr": { command: "show route {ip}" },
      "huawei-vrp": { command: "display ip routing-table {ip}" },
      "juniper-junos": { command: "show route {ip}" },
      "extreme-exos": { command: "show iproute" },
      mikrotik: { command: "/ip route print" },
      edgeos: { command: "show ip route {ip}" },
      fortinet: { command: "get router info routing-table details {ip}" },
      "nokia-sros": { command: "show router route-table {ip}" },
      datacom: { command: "show ip route", note: "Mostra a tabela inteira." },
      "intelbras-8820i": { command: "route show", note: "Mostra a tabela inteira." },
      "intelbras-g16": {
        command: "show ip route static",
        note: "O manual só documenta as rotas estáticas.",
      },
    },
  },
  {
    id: "rota-vrf",
    step: "alcance",
    title: "Ver rota para um IP dentro de uma VRF",
    explain: "Como a rota normal, mas na tabela da VRF (gerência, VPN do cliente).",
    keywords: ["rota", "route", "vrf", "vpn-instance", "routing-instance", "gerência", "tabela"],
    fields: [VRF, IP],
    commands: {
      "cisco-ios": { command: "show ip route vrf {vrf} {ip}" },
      "cisco-iosxr": { command: "show route vrf {vrf} {ip}" },
      "huawei-vrp": { command: "display ip routing-table vpn-instance {vrf} {ip}" },
      "juniper-junos": { command: "show route table {vrf}.inet.0 {ip}" },
      mikrotik: { command: "/ip route print where routing-table={vrf}" },
    },
  },
  // ------------------------------------------------------------------ 3. porta
  {
    id: "interfaces-resumo",
    step: "porta",
    title: "Ver estado das interfaces (resumo)",
    explain: "Uma linha por interface: se está up/down e o IP. Mostra rápido o que caiu.",
    read: "Status 'up' e protocolo 'up' = funcionando. 'administratively down' = desligada na configuração.",
    keywords: ["interface", "porta", "status", "up", "down", "brief", "resumo", "terse"],
    commands: {
      "cisco-ios": { command: "show ip interface brief" },
      "cisco-iosxr": { command: "show ipv4 interface brief" },
      "huawei-vrp": { command: "display interface brief" },
      "juniper-junos": { command: "show interfaces terse" },
      "extreme-exos": { command: "show ports no-refresh" },
      mikrotik: { command: "/interface print" },
      edgeos: { command: "show interfaces" },
      fortinet: { command: "get system interface physical" },
      "nokia-sros": { command: "show port" },
      datacom: { command: "show ip interface brief" },
      intelbras: {
        command: "show interfaces",
        note: "Nos modelos PoE L2+ com porta 1/0/x: show interface status.",
      },
      "intelbras-g16": { command: "show interface brief" },
      "zte-olt": { command: "show ip interface brief" },
      "intelbras-22": { command: "show interface brief" },
    },
  },
  {
    id: "interface-detalhe",
    step: "porta",
    title: "Ver detalhes da interface (erros, taxa, quedas)",
    explain:
      "Contadores da interface: tráfego de entrada e saída, erros (CRC), descartes e quando caiu por último.",
    read: "Erros CRC ou input errors crescendo = cabo, fibra ou SFP com problema. 'Output' é o que sai para o cliente (download dele).",
    keywords: [
      "interface",
      "detalhe",
      "erros",
      "crc",
      "drops",
      "descarte",
      "taxa",
      "tráfego",
      "banda",
      "contadores",
      "oscilação",
      "flap",
    ],
    fields: [PORTA],
    commands: {
      "cisco-ios": { command: "show interfaces {porta}" },
      "cisco-iosxr": { command: "show interfaces {porta}" },
      "huawei-vrp": { command: "display interface {porta}" },
      "juniper-junos": { command: "show interfaces {porta} extensive" },
      "extreme-exos": { command: "show ports {porta} information detail" },
      mikrotik: { command: '/interface print stats where name="{porta}"' },
      edgeos: { command: "show interfaces ethernet {porta}", note: "Porta como eth0." },
      fortinet: { command: "get hardware nic {porta}" },
      "nokia-sros": { command: "show port {porta} detail", note: "Porta como 1/1/1." },
      datacom: { command: "show interface {porta}", note: "Porta como gigabit-ethernet 1/1/1." },
      "intelbras-8820i": {
        command: "port show {porta}",
        note: "Porta com o tipo e o número: gpon 1, eth 1 ou xeth 1.",
      },
      fiberhome: {
        command: "show port {porta}",
        note: "Antes, entre no menu: cd device. Porta como 19:1 (placa:porta).",
      },
      "intelbras-22": { command: "show interface {porta}", note: "Porta como GigaEthernet 0/1." },
    },
  },
  {
    id: "optica",
    step: "porta",
    title: "Ver sinal óptico (fibra / SFP)",
    explain: "Potência de transmissão (Tx) e recepção (Rx) do módulo óptico da porta.",
    read: "Rx muito baixo (ex.: abaixo de −25 dBm) ou −40 / -Inf: fibra suja, dobrada, rompida ou ponta desligada.",
    keywords: [
      "sinal",
      "fibra",
      "óptica",
      "optica",
      "sfp",
      "transceiver",
      "potência",
      "rx",
      "tx",
      "dbm",
      "atenuação",
    ],
    fields: [PORTA],
    commands: {
      "cisco-ios": { command: "show interfaces {porta} transceiver detail" },
      "cisco-iosxr": {
        command: "show controllers {porta} phy",
        note: "Em versões mais novas do IOS-XR: show controllers optics {porta}.",
      },
      "huawei-vrp": { command: "display transceiver interface {porta} verbose" },
      "juniper-junos": { command: "show interfaces diagnostics optics {porta}" },
      "extreme-exos": { command: "show ports {porta} transceiver information detail" },
      mikrotik: { command: "/interface ethernet monitor {porta} once" },
      edgeos: {
        command: "show interfaces ethernet {porta} physical",
        note: "Porta como eth0. O sinal só aparece se o módulo informar.",
      },
      fortinet: {
        command: "get system interface transceiver",
        note: "Mostra todos os módulos de uma vez.",
      },
      "nokia-sros": {
        command: "show port {porta} detail",
        note: "Veja o fim da saída: a parte do transceiver traz Tx e Rx.",
      },
      datacom: { command: "show interface transceivers", note: "Mostra todos os módulos." },
      "intelbras-8820i": {
        command: "sfp show {porta}",
        note: "Porta com o tipo e o número: gpon 1, eth 1 ou xeth 1.",
      },
      "intelbras-g16": {
        command: "show interface sfp gpon {porta}",
        note: "Porta como 0/3. Para a uplink, troque gpon por eth.",
      },
    },
  },
  {
    id: "lldp",
    step: "porta",
    title: "Ver quem está ligado em cada porta (LLDP)",
    explain:
      "Mostra o equipamento vizinho em cada porta (nome e porta do outro lado), quando o LLDP está ligado.",
    keywords: ["lldp", "cdp", "vizinho", "neighbor", "quem", "outro lado", "parceiro"],
    commands: {
      "cisco-ios": {
        command: "show lldp neighbors",
        note: "Equipamentos Cisco também respondem por CDP: show cdp neighbors.",
      },
      "cisco-iosxr": { command: "show lldp neighbors" },
      "huawei-vrp": { command: "display lldp neighbor brief" },
      "juniper-junos": { command: "show lldp neighbors" },
      "extreme-exos": { command: "show lldp neighbors" },
      mikrotik: { command: "/ip neighbor print" },
      edgeos: { command: "show lldp neighbors" },
      "nokia-sros": { command: "show system lldp neighbor" },
      intelbras: { command: "show lldp neighbor" },
      "intelbras-22": { command: "show lldp neighbors" },
    },
  },
  {
    id: "lag",
    step: "porta",
    title: "Ver portas agregadas (LAG, bundle, Eth-Trunk)",
    explain: "Mostra os grupos de portas somadas e quais membros estão ativos.",
    read: "Membro fora do grupo = menos banda e risco de queda: confira o LACP e a fibra daquela porta.",
    keywords: [
      "lag",
      "lacp",
      "bundle",
      "eth-trunk",
      "port-channel",
      "etherchannel",
      "agregação",
      "bonding",
    ],
    commands: {
      "cisco-ios": { command: "show etherchannel summary" },
      "cisco-iosxr": { command: "show bundle" },
      "huawei-vrp": { command: "display eth-trunk" },
      "juniper-junos": { command: "show lacp interfaces" },
      "extreme-exos": { command: "show sharing" },
      mikrotik: { command: "/interface bonding print detail" },
      "nokia-sros": { command: "show lag" },
      datacom: { command: "show link-aggregation brief" },
      "intelbras-22": {
        command: "show aggregator-group 1 summary",
        note: "Troque o 1 pelo número do grupo.",
      },
    },
  },
  // ------------------------------------------------------------------ 4. camada 2
  {
    id: "vlan",
    step: "camada2",
    title: "Ver em quais portas está uma VLAN",
    explain: "Mostra a VLAN e as portas por onde ela passa (tagged ou untagged).",
    keywords: ["vlan", "porta", "trunk", "tagged", "access", "passa"],
    fields: [VLAN],
    commands: {
      "cisco-ios": { command: "show vlan id {vlan}" },
      "huawei-vrp": { command: "display vlan {vlan}" },
      "extreme-exos": { command: "show vlan tag {vlan}" },
      mikrotik: { command: "/interface vlan print where vlan-id={vlan}" },
      datacom: {
        command: "show vlan membership brief",
        note: "Mostra todas as VLANs e as portas de cada uma.",
      },
      intelbras: { command: "show vlan {vlan}" },
      "intelbras-8820i": { command: "bridge show vlan {vlan}" },
      "intelbras-g16": { command: "show vlan brief", note: "Mostra todas as VLANs." },
      "intelbras-22": { command: "show vlan id {vlan}" },
    },
  },
  {
    id: "mac-vlan",
    step: "camada2",
    title: "Ver MACs aprendidos numa VLAN",
    explain:
      "Lista os MACs que o equipamento aprendeu na VLAN. Se não aprende o MAC do cliente, o problema está antes (cabo, ONU, CPE).",
    keywords: ["mac", "aprendendo", "fdb", "vlan", "tabela", "cpe"],
    fields: [VLAN],
    commands: {
      "cisco-ios": { command: "show mac address-table vlan {vlan}" },
      "huawei-vrp": { command: "display mac-address vlan {vlan}" },
      "juniper-junos": { command: "show ethernet-switching table vlan-id {vlan}" },
      "extreme-exos": {
        command: "show fdb vlan {vlan}",
        note: "No EXOS a VLAN costuma ser informada pelo nome.",
      },
      mikrotik: { command: "/interface bridge host print" },
      datacom: { command: "show mac-address-table", note: "Mostra a tabela inteira." },
      intelbras: {
        command: "show mac-address all",
        note: "Nos modelos PoE L2+ com porta 1/0/x: show mac address-table vid (número da VLAN).",
      },
      "intelbras-g16": { command: "show mac-address-table vlan {vlan}" },
      "intelbras-22": { command: "show mac address-table", note: "Mostra a tabela inteira." },
    },
  },
  {
    id: "arp",
    step: "camada2",
    title: "Ver tabela ARP (IP × MAC)",
    explain:
      "Relaciona IPs e MACs vistos pelo equipamento. Mostra se o equipamento do outro lado respondeu.",
    keywords: ["arp", "ip", "mac", "vizinho"],
    commands: {
      "cisco-ios": { command: "show ip arp" },
      "cisco-iosxr": { command: "show arp" },
      "huawei-vrp": { command: "display arp" },
      "juniper-junos": { command: "show arp no-resolve" },
      "extreme-exos": { command: "show iparp" },
      mikrotik: { command: "/ip arp print" },
      edgeos: { command: "show arp" },
      fortinet: { command: "get system arp" },
      "nokia-sros": { command: "show router arp" },
      datacom: { command: "show ip host-table" },
      intelbras: { command: "show arp" },
      "intelbras-g16": { command: "show arp all" },
      "intelbras-22": { command: "show arp" },
    },
  },
  {
    id: "arp-vrf",
    step: "camada2",
    title: "Ver ARP dentro de uma VRF",
    explain:
      "ARP da VRF (gerência, VPN): mostra se o equipamento do cliente respondeu naquela VRF.",
    keywords: ["arp", "vrf", "vpn-instance", "gerência", "mac"],
    fields: [VRF],
    commands: {
      "cisco-ios": { command: "show ip arp vrf {vrf}" },
      "cisco-iosxr": { command: "show arp vrf {vrf}" },
      "huawei-vrp": { command: "display arp vpn-instance {vrf}" },
    },
  },
  {
    id: "dhcp-clientes",
    step: "camada2",
    title: "Ver IPs entregues por DHCP",
    explain: "Lista os IPs que o equipamento entregou por DHCP, com o MAC de quem recebeu.",
    keywords: ["dhcp", "lease", "ip", "mac", "entregue", "cliente", "lan"],
    commands: {
      "cisco-ios": { command: "show ip dhcp binding" },
      mikrotik: { command: "/ip dhcp-server lease print" },
      edgeos: { command: "show dhcp leases", note: "No VyOS: show dhcp server leases." },
      fortinet: { command: "execute dhcp lease-list" },
    },
  },
  {
    id: "l2-servico",
    step: "camada2",
    title: "Ver serviço L2 (xconnect, VPLS, VSI)",
    explain: "Estado dos circuitos de camada 2 (ponto a ponto e VPLS) entre PEs.",
    read: "UP nas duas pontas = circuito no ar. DOWN de um lado: confira o PE remoto e o LDP.",
    keywords: [
      "l2",
      "l2vpn",
      "xconnect",
      "xcon",
      "vpls",
      "vsi",
      "pseudowire",
      "bridge-domain",
      "l2l",
    ],
    fields: [SERVICO],
    commands: {
      "cisco-ios": { command: "show xconnect all" },
      "cisco-iosxr": {
        command: "show l2vpn xconnect",
        note: "Para VPLS/bridge: show l2vpn bridge-domain.",
      },
      "huawei-vrp": { command: "display vsi name {servico}" },
      "juniper-junos": { command: "show vpls connections instance {servico} brief" },
      "nokia-sros": {
        command: "show service service-using",
        note: "Lista todos os serviços. Para um só: show service id (número) base.",
      },
      datacom: { command: "show mpls l2vpn vpws-group brief" },
    },
  },
  // ------------------------------------------------------------------ 5. roteamento
  {
    id: "bgp-vizinhos",
    step: "roteamento",
    title: "Ver vizinhos BGP",
    explain: "Lista as sessões BGP (tabela global) e o estado de cada uma.",
    read: "Established (ou um número de prefixos no lugar do estado) = sessão no ar. Idle/Active/Connect = sessão caída.",
    keywords: ["bgp", "peer", "vizinho", "neighbor", "sessão", "established", "summary"],
    commands: {
      "cisco-ios": { command: "show ip bgp summary" },
      "cisco-iosxr": { command: "show bgp summary" },
      "huawei-vrp": { command: "display bgp peer" },
      "juniper-junos": { command: "show bgp summary" },
      "extreme-exos": { command: "show bgp neighbor" },
      mikrotik: {
        command: "/routing bgp session print",
        note: "No RouterOS 6: /routing bgp peer print.",
      },
      edgeos: { command: "show ip bgp summary", note: "No VyOS novo: show bgp ipv4 summary." },
      fortinet: { command: "get router info bgp summary" },
      "nokia-sros": { command: "show router bgp summary" },
      datacom: { command: "show ip bgp neighbor" },
    },
  },
  {
    id: "bgp-vrf",
    step: "roteamento",
    title: "Ver vizinhos BGP de uma VRF",
    explain: "Sessões BGP de uma VPN L3 (cliente com várias unidades).",
    read: "Established = unidade conversando com o PE. Caída: confira a interface e o ping na VRF.",
    keywords: ["bgp", "vrf", "vpn", "vpnv4", "vpn-instance", "peer", "unidade", "l3"],
    fields: [VRF],
    commands: {
      "cisco-ios": { command: "show bgp vpnv4 unicast vrf {vrf} summary" },
      "cisco-iosxr": { command: "show bgp vrf {vrf} summary" },
      "huawei-vrp": { command: "display bgp vpnv4 vpn-instance {vrf} peer" },
      "juniper-junos": { command: "show bgp summary instance {vrf}" },
    },
  },
  {
    id: "bgp-recebidas",
    step: "roteamento",
    title: "Ver rotas recebidas de um vizinho BGP",
    explain: "O que o vizinho está anunciando para nós.",
    keywords: ["bgp", "rotas", "recebidas", "received", "prefixos", "vizinho"],
    fields: [VIZINHO],
    commands: {
      "cisco-ios": {
        command: "show ip bgp neighbors {vizinho} received-routes",
        note: "Precisa de soft-reconfiguration inbound no vizinho; sem isso, troque received-routes por routes.",
      },
      "cisco-iosxr": { command: "show bgp neighbor {vizinho} routes" },
      "huawei-vrp": { command: "display bgp routing-table peer {vizinho} received-routes" },
      "juniper-junos": { command: "show route receive-protocol bgp {vizinho}" },
      edgeos: {
        command: "show ip bgp neighbors {vizinho} received-routes",
        note: "Precisa de soft-reconfiguration inbound no vizinho.",
      },
    },
  },
  {
    id: "bgp-anunciadas",
    step: "roteamento",
    title: "Ver rotas anunciadas a um vizinho BGP",
    explain: "O que nós estamos anunciando para o vizinho (ex.: um bloco em mitigação de DDoS).",
    keywords: [
      "bgp",
      "rotas",
      "anunciadas",
      "advertised",
      "anúncio",
      "mitigação",
      "ddos",
      "prefixos",
    ],
    fields: [VIZINHO],
    commands: {
      "cisco-ios": { command: "show ip bgp neighbors {vizinho} advertised-routes" },
      "cisco-iosxr": { command: "show bgp neighbor {vizinho} advertised-routes" },
      "huawei-vrp": { command: "display bgp routing-table peer {vizinho} advertised-routes" },
      "juniper-junos": { command: "show route advertising-protocol bgp {vizinho}" },
      edgeos: { command: "show ip bgp neighbors {vizinho} advertised-routes" },
    },
  },
  {
    id: "ospf-vizinhos",
    step: "roteamento",
    title: "Ver vizinhos OSPF",
    explain: "Lista os vizinhos OSPF e o estado da adjacência.",
    read: "Full = adjacência formada. Init/2-Way/ExStart presos = problema de MTU, área ou autenticação.",
    keywords: ["ospf", "vizinho", "neighbor", "peer", "adjacência", "igp"],
    commands: {
      "cisco-ios": { command: "show ip ospf neighbor" },
      "cisco-iosxr": { command: "show ospf neighbor" },
      "huawei-vrp": { command: "display ospf peer brief" },
      "juniper-junos": { command: "show ospf neighbor" },
      "extreme-exos": { command: "show ospf neighbor" },
      mikrotik: { command: "/routing ospf neighbor print" },
      edgeos: { command: "show ip ospf neighbor" },
      fortinet: { command: "get router info ospf neighbor" },
      "nokia-sros": { command: "show router ospf neighbor" },
      datacom: { command: "show ip ospf neighbor" },
    },
  },
  {
    id: "isis-vizinhos",
    step: "roteamento",
    title: "Ver vizinhos IS-IS",
    explain: "Lista os vizinhos IS-IS e o estado da adjacência.",
    read: "Up = adjacência formada. Init preso = problema de MTU, nível ou autenticação.",
    keywords: ["isis", "is-is", "vizinho", "neighbor", "adjacência", "igp"],
    commands: {
      "cisco-ios": { command: "show isis neighbors" },
      "cisco-iosxr": { command: "show isis neighbors" },
      "huawei-vrp": { command: "display isis peer" },
      "juniper-junos": { command: "show isis adjacency" },
      "nokia-sros": { command: "show router isis adjacency" },
    },
  },
  {
    id: "mpls-ldp",
    step: "roteamento",
    title: "Ver vizinhos MPLS LDP",
    explain: "Sessões LDP com os outros PEs. Sem LDP, os circuitos L2 e as VPNs L3 entre PEs caem.",
    keywords: ["mpls", "ldp", "label", "sessão", "vizinho", "backbone"],
    commands: {
      "cisco-ios": { command: "show mpls ldp neighbor" },
      "cisco-iosxr": { command: "show mpls ldp neighbor" },
      "huawei-vrp": { command: "display mpls ldp session" },
      "juniper-junos": { command: "show ldp neighbor" },
      mikrotik: { command: "/mpls ldp neighbor print" },
      "nokia-sros": { command: "show router ldp session" },
      datacom: { command: "show mpls ldp neighbor" },
    },
  },
  // ------------------------------------------------------------------ 6. histórico
  {
    id: "logs",
    step: "historico",
    title: "Procurar nos logs",
    explain:
      "Filtra o log do equipamento por um texto (ex.: o nome da porta) para ver quedas e eventos.",
    keywords: ["log", "logs", "evento", "queda", "histórico", "syslog", "caiu"],
    fields: [TEXTO],
    commands: {
      "cisco-ios": { command: "show logging | include {texto}" },
      "cisco-iosxr": { command: "show logging | include {texto}" },
      "huawei-vrp": { command: "display logbuffer | include {texto}" },
      "juniper-junos": { command: "show log messages | match {texto}" },
      "extreme-exos": { command: "show log" },
      mikrotik: { command: '/log print where message~"{texto}"' },
      edgeos: { command: "show log | match {texto}" },
      fortinet: {
        command: "execute log display",
        note: "Mostra o log do filtro atual do equipamento.",
      },
      datacom: { command: "show log tail 50", note: "Últimas 50 linhas do log." },
      intelbras: {
        command: "show logging buffered",
        note: "Nos modelos PoE L2+ com porta 1/0/x: show logging buffer level 5.",
      },
      "intelbras-8820i": { command: "log show grep {texto}" },
      "intelbras-g16": { command: "show logging buffered", note: "Mostra o log inteiro." },
      "intelbras-22": { command: "show logging", note: "Mostra o log inteiro." },
    },
  },
  {
    id: "uptime",
    step: "historico",
    title: "Ver uptime e versão",
    explain:
      "Há quanto tempo o equipamento está ligado. Uptime baixo indica que reiniciou (queda de energia, travamento): ajuda a fechar massivo.",
    keywords: ["uptime", "versão", "version", "reiniciou", "ligado", "energia", "massivo"],
    commands: {
      "cisco-ios": { command: "show version | include uptime" },
      "cisco-iosxr": { command: "show version | include uptime" },
      "huawei-vrp": { command: "display version | include uptime" },
      "juniper-junos": { command: "show system uptime" },
      "extreme-exos": { command: "show switch | include UpTime" },
      mikrotik: { command: "/system resource print" },
      edgeos: { command: "show version" },
      fortinet: { command: "get system performance status" },
      "nokia-sros": { command: "show system information" },
      datacom: {
        command: "show platform",
        note: "Mostra placas, fontes e estado, sem o tempo ligado.",
      },
      intelbras: {
        command: "show version",
        note: "Nos modelos PoE L2+ com porta 1/0/x: show system-info.",
      },
      "intelbras-g16": { command: "show system", note: "A versão sai em show version." },
      "zte-olt": { command: "show card", note: "Mostra as placas e o estado de cada uma." },
      "intelbras-22": { command: "show version" },
    },
  },
  {
    id: "mudancas",
    step: "historico",
    title: "Ver as últimas alterações de configuração",
    explain: "Quem mudou o quê e quando. Útil quando algo parou depois de uma manutenção.",
    keywords: [
      "commit",
      "alteração",
      "mudança",
      "rollback",
      "histórico",
      "quem mudou",
      "configuração",
    ],
    commands: {
      "cisco-ios": {
        command: "show archive log config all",
        note: "Só funciona se o 'archive log config' estiver ligado no equipamento.",
      },
      "cisco-iosxr": { command: "show configuration commit list" },
      "huawei-vrp": {
        command: "display configuration commit list",
        note: "Só em VRP com commit em duas etapas (ex.: NE e CE); nos outros não existe.",
      },
      "juniper-junos": {
        command: "show system commit",
        note: "Para ver o que mudou no último commit: show configuration | compare rollback 1.",
      },
      datacom: { command: "show configuration commit list" },
    },
  },
  {
    id: "cpu-memoria",
    step: "historico",
    title: "Ver CPU e memória",
    explain:
      "Uso de processador e memória. CPU alta pode causar perda de pacote, lentidão e queda de sessões.",
    keywords: ["cpu", "memória", "memoria", "processador", "carga", "lento", "lentidão"],
    commands: {
      "cisco-ios": { command: "show processes cpu history" },
      "cisco-iosxr": { command: "show processes cpu" },
      "huawei-vrp": { command: "display cpu-usage" },
      "juniper-junos": { command: "show chassis routing-engine" },
      "extreme-exos": { command: "show cpu-monitoring" },
      mikrotik: { command: "/system resource print" },
      fortinet: { command: "get system performance status" },
      "nokia-sros": { command: "show system cpu" },
      intelbras: {
        command: "show cpu",
        note: "Memória: show memory. Nos modelos PoE L2+ com porta 1/0/x: show cpu-utilization e show memory-utilization.",
      },
      "intelbras-g16": { command: "show cpu-utilization", note: "Memória: show memory." },
      "zte-olt": { command: "show processor" },
    },
  },
  // ------------------------------------------------------------------ OLT
  {
    id: "olt-ont-resumo",
    step: "olt",
    title: "Ver estado das ONTs de uma PON",
    explain: "Lista as ONTs da PON com estado (online/offline), causa da última queda e descrição.",
    read: "Last down cause 'LOS'/'LOSi' = perda de sinal (fibra). 'dying-gasp' = ONT perdeu energia.",
    keywords: [
      "olt",
      "ont",
      "onu",
      "pon",
      "gpon",
      "estado",
      "offline",
      "loss",
      "los",
      "dying-gasp",
      "energia",
    ],
    fields: [PLACA, PON],
    commands: {
      "huawei-olt": {
        command: "display ont info summary {pon}",
        note: "Rodar dentro da interface gpon (ex.: interface gpon 0/1).",
      },
      datacom: {
        command: "show interface gpon {pon} onu",
        note: "A PON tem o formato chassi/placa/porta (ex.: 1/1/1).",
      },
      "intelbras-8820i": { command: "onu status gpon {pon}", note: "PON é só o número (1 a 8)." },
      "intelbras-g16": {
        command: "show ont brief interface gpon {pon}",
        note: "A PON tem o formato placa/porta.",
      },
      "zte-olt": {
        command: "show gpon onu state gpon-olt_{pon}",
        note: "A PON tem o formato rack/placa/porta. Na C600/C650 a escrita muda: gpon_olt-1/2/1.",
      },
      fiberhome: {
        command: "show onu_state slot {placa} link {pon} onu all",
        note: "Antes, entre no menu: cd gpononu. Se a versão recusar, troque onu all por onulist e o número da ONU.",
      },
    },
  },
  {
    id: "olt-ont-sinal",
    step: "olt",
    title: "Ver sinal óptico de uma ONT",
    explain: "Potência recebida pela ONT e pela OLT. Mostra se o problema é fibra.",
    read: "Rx da ONT muito baixo (ex.: abaixo de −27 dBm) = atenuação na fibra ou conector.",
    keywords: ["olt", "ont", "onu", "sinal", "fibra", "óptica", "rx", "dbm", "atenuação"],
    fields: [PLACA, PON, ONT],
    commands: {
      "huawei-olt": {
        command: "display ont optical-info {pon} {ont}",
        note: "Rodar dentro da interface gpon.",
      },
      datacom: {
        command: "show interface gpon {pon} onu {ont}",
        note: "A PON tem o formato chassi/placa/porta (ex.: 1/1/1). Veja Rx Optical Power.",
      },
      "intelbras-8820i": {
        command: "onu status gpon {pon} onu {ont}",
        note: "Veja OLT Rx Power e ONU Rx Power.",
      },
      "intelbras-g16": {
        command: "show ont optical-info {pon}/{ont}",
        note: "A PON tem o formato placa/porta. O manual pede Rx entre -8 e -28 dBm.",
      },
      "zte-olt": {
        command: "show pon power attenuation gpon-onu_{pon}:{ont}",
        note: "A PON tem o formato rack/placa/porta. Na C600/C650 a escrita muda: gpon_onu-1/2/1:1.",
      },
      fiberhome: {
        command: "show optic_module slot {placa} link {pon} onu {ont}",
        note: "Antes, entre no menu: cd gpononu. RECV POWER é o sinal que chega na ONU. Na linha AN6000, dentro da interface pon: show onu optical-info (número da ONU).",
      },
    },
  },
  {
    id: "olt-ont-portas",
    step: "olt",
    title: "Ver portas ethernet de uma ONT",
    explain: "Mostra se as portas LAN da ONT estão ligadas (cabo até o roteador do cliente).",
    keywords: ["olt", "ont", "onu", "porta", "lan", "eth", "cabo", "roteador"],
    fields: [PLACA, PON, ONT],
    commands: {
      "huawei-olt": {
        command: "display ont port state {pon} {ont} eth-port all",
        note: "Rodar dentro da interface gpon.",
      },
      datacom: {
        command: "show interface gpon {pon} onu {ont} ethernet",
        note: "A PON tem o formato chassi/placa/porta (ex.: 1/1/1).",
      },
      "intelbras-g16": {
        command: "show ont port-status {pon}/{ont} port 1",
        note: "A PON tem o formato placa/porta.",
      },
    },
  },
  {
    id: "olt-ont-serial",
    step: "olt",
    title: "Achar ONT pelo serial",
    explain: "Localiza a ONT (placa, PON e ID) pelo número de série.",
    keywords: ["olt", "ont", "onu", "serial", "sn", "achar", "localizar"],
    fields: [SN],
    commands: {
      "huawei-olt": { command: 'display ont info by-sn "{sn}"' },
      datacom: { command: "show interface gpon onu | include {sn}" },
      "intelbras-g16": { command: "show ont brief sn string-hex {sn}" },
      fiberhome: {
        command: "show onu-authinfo phy-id {sn}",
        note: "Antes, entre no menu: cd gpononu.",
      },
    },
  },
  {
    id: "olt-ont-mac",
    step: "olt",
    title: "Ver MACs atrás de uma ONT",
    explain: "Mostra os MACs aprendidos pela ONT. Sem MAC, o roteador do cliente não está falando.",
    keywords: ["olt", "ont", "onu", "mac", "roteador", "cliente", "aprendendo"],
    fields: [PLACA, PON, ONT],
    commands: {
      "intelbras-8820i": { command: "bridge show mac gpon {pon} onu {ont}" },
      "intelbras-g16": {
        command: "show ont mac-address-table {pon}/{ont}",
        note: "A PON tem o formato placa/porta.",
      },
      "huawei-olt": {
        command: "display mac-address ont {pon} {ont}",
        note: "PON completa, como 0/1/3.",
      },
      fiberhome: {
        command: "show mac_list slot {placa} link {pon} onu {ont} port 1",
        note: "Antes, entre no menu: cd gpononu.",
      },
    },
  },
  {
    id: "olt-autofind",
    step: "olt",
    title: "Ver ONTs aguardando autorização",
    explain: "ONTs conectadas na fibra que ainda não foram cadastradas na OLT (com serial e PON).",
    keywords: ["olt", "ont", "onu", "autofind", "autorizar", "nova", "provisionar"],
    commands: {
      "huawei-olt": { command: "display ont autofind all" },
      datacom: { command: "show interface gpon discovered-onus" },
      "intelbras-8820i": { command: "onu show" },
      "intelbras-g16": { command: "show ont-find list interface gpon all" },
      "zte-olt": { command: "show gpon onu uncfg", note: "Na C600/C650: show pon onu uncfg." },
      fiberhome: {
        command: "show discovery slot all link all",
        note: "Antes, entre no menu: cd gpononu.",
      },
    },
  },
];

/** Sem acento e minúsculo, para a busca achar "optica" e "Óptica". */
function normalize(text: string): string {
  return text.normalize("NFD").replace(/\p{M}/gu, "").toLowerCase();
}

/** Intenções que casam com a busca e existem para o fabricante. Busca vazia = todas. */
export function searchLibrary(query: string, vendor: LibraryVendor): CommandIntent[] {
  const words = normalize(query).split(/\s+/).filter(Boolean);
  return LIBRARY.filter((intent) => {
    if (!intent.commands[vendor]) return false;
    const haystack = normalize(
      [
        intent.title,
        intent.explain,
        ...intent.keywords,
        intent.commands[vendor]?.command ?? "",
      ].join(" "),
    );
    return words.every((word) => haystack.includes(word));
  });
}

/** Campos usados pelo comando deste fabricante (alguns fabricantes não usam todos). */
export function fieldsFor(intent: CommandIntent, vendor: LibraryVendor): CommandField[] {
  const command = intent.commands[vendor]?.command ?? "";
  return (intent.fields ?? []).filter((field) => command.includes(`{${field.name}}`));
}

/**
 * Valor de campo aceito: uma linha curta, sem controle nem invisíveis, sem `;`, `&`, `|`, `<`, `>` ou aspas
 * (não dá para virar outro comando nem mudar o filtro).
 */
export function validFieldValue(value: string): boolean {
  return (
    value.trim().length > 0 &&
    value.length <= 80 &&
    // eslint-disable-next-line no-control-regex
    !/[\u0000-\u001f\u007f-\u009f\u200b-\u200f\u2028-\u202e\u2060-\u206f\ufeff;&<>|"'`$\\]/.test(
      value,
    )
  );
}

/** Comando pronto para inserir (sem Enter), ou `null` se falta campo ou há valor inválido. */
export function buildCommand(
  intent: CommandIntent,
  vendor: LibraryVendor,
  values: Record<string, string>,
): string | null {
  const template = intent.commands[vendor]?.command;
  if (!template) return null;
  let ok = true;
  const command = template.replace(/\{(\w+)\}/g, (_, name: string) => {
    const value = values[name] ?? "";
    if (!validFieldValue(value)) ok = false;
    return value.trim();
  });
  return ok ? command : null;
}
