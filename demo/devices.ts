/**
 * Equipamentos da demonstração. **Tudo é fictício**: IPs das faixas de documentação (RFC 5737),
 * AS de documentação (RFC 5398) e nomes "LAB". Nunca colocar aqui saída de equipamento real.
 */
export interface Device {
  prompt: string;
  /** Rodado sozinho ao conectar, para a tela não começar vazia. */
  first: string;
  commands: Record<string, string>;
}

const PING_CISCO = `Type escape sequence to abort.
Sending 5, 100-byte ICMP Echos to 192.0.2.1, timeout is 2 seconds:
!!!!!
Success rate is 100 percent (5/5), round-trip min/avg/max = 1/2/4 ms`;

export const DEVICES: Record<string, Device> = {
  "192.0.2.1": {
    prompt: "RP/0/RSP0/CPU0:CORE-LAB-01#",
    first: "show bgp summary",
    commands: {
      "show bgp summary": `BGP router identifier 192.0.2.1, local AS number 64500
BGP main routing table version 48210

Neighbor        Spk    AS MsgRcvd MsgSent   TblVer  InQ OutQ  Up/Down  St/PfxRcd
192.0.2.11        0 64500   90412   90377    48210    0    0    9w2d        412
192.0.2.12        0 64500   88120   88093    48210    0    0    9w2d        398
198.51.100.1      0 64501   45210   45188    48210    0    0    3w4d       1204
203.0.113.9       0 64510    1022    1041        0    0    0 00:14:32 Idle`,
      "show ipv4 interface brief": `Interface                      IP-Address      Status          Protocol Vrf-Name
Loopback0                      192.0.2.1       Up              Up       default
TenGigE0/0/0/0                 192.0.2.33      Up              Up       default
TenGigE0/0/0/1                 192.0.2.37      Up              Up       default
TenGigE0/0/0/2                 203.0.113.10    Down            Down     default
TenGigE0/0/0/3                 unassigned      Shutdown        Down     default`,
      "show interfaces description": `Interface          Status      Protocol    Description
Lo0                up          up          ROUTER-ID
Te0/0/0/0          up          up          LAB: RTR-LAB-01
Te0/0/0/1          up          up          LAB: RTR-LAB-02
Te0/0/0/2          down        down        LAB: TRANSITO-EXEMPLO
Te0/0/0/3          admin-down  admin-down  LIVRE`,
      "show running-config": `Building configuration...
!! IOS XR Configuration (LAB)
hostname CORE-LAB-01
interface Loopback0
 ipv4 address 192.0.2.1 255.255.255.255
!
interface TenGigE0/0/0/0
 description LAB: RTR-LAB-01
 ipv4 address 192.0.2.33 255.255.255.252
!
router bgp 64500
 neighbor 203.0.113.9
  remote-as 64510
  description LAB: TRANSITO-EXEMPLO
 !
!
end`,
      "ping 192.0.2.11": PING_CISCO.replace("192.0.2.1,", "192.0.2.11,"),
    },
  },
  "192.0.2.11": {
    prompt: "RTR-LAB-01#",
    first: "show ip interface brief",
    commands: {
      "show ip interface brief": `Interface              IP-Address      OK? Method Status                Protocol
GigabitEthernet0/0     192.0.2.34      YES NVRAM  up                    up
GigabitEthernet0/1     198.51.100.1    YES NVRAM  up                    up
GigabitEthernet0/2     unassigned      YES NVRAM  administratively down down
GigabitEthernet0/3     203.0.113.1     YES NVRAM  down                  down
Loopback0              192.0.2.11      YES NVRAM  up                    up`,
      "show arp": `Protocol  Address          Age (min)  Hardware Addr   Type   Interface
Internet  192.0.2.33              4   001b.5400.5301  ARPA   GigabitEthernet0/0
Internet  198.51.100.1            -   001b.5400.5311  ARPA   GigabitEthernet0/1
Internet  198.51.100.21          12   0004.9600.5321  ARPA   GigabitEthernet0/1
Internet  198.51.100.30           2   cc2d.e000.5330  ARPA   GigabitEthernet0/1
Internet  198.51.100.254          0   0000.5e00.010a  ARPA   GigabitEthernet0/1`,
      "show interfaces description": `Interface                      Status         Protocol Description
Gi0/0                          up             up       LAB: CORE-LAB-01
Gi0/1                          up             up       LAB: SW-LAB-01
Gi0/2                          admin down     down     LIVRE
Gi0/3                          down           down     LAB: CLIENTE-EXEMPLO`,
      "show interfaces gigabitethernet0/1": `GigabitEthernet0/1 is up, line protocol is up
  Hardware is iGbE, address is 001b.5400.5311
  Description: LAB: SW-LAB-01
  Internet address is 198.51.100.1/24
  Full Duplex, 1Gbps, media type is SX
  5 minute input rate 48211000 bits/sec, 9120 packets/sec
     0 runts, 0 giants, 0 throttles
     12 input errors, 12 CRC, 0 frame, 0 overrun, 0 ignored`,
      "show running-config": `Building configuration...

Current configuration : 612 bytes
version 15.9
service timestamps log datetime msec
hostname RTR-LAB-01
!
interface GigabitEthernet0/1
 description LAB: SW-LAB-01
 ip address 198.51.100.1 255.255.255.0
!
interface GigabitEthernet0/2
 no ip address
 shutdown
!
router bgp 64500
 neighbor 192.0.2.1 remote-as 64500
!
end`,
      "ping 192.0.2.1": PING_CISCO,
    },
  },
  "192.0.2.12": {
    prompt: "<RTR-LAB-02>",
    first: "display interface brief",
    commands: {
      "display interface brief": `PHY: Physical
*down: administratively down
InUti/OutUti: input utility/output utility
Interface                   PHY   Protocol  InUti OutUti   inErrors  outErrors
GigabitEthernet0/1/0        up    up          12%    31%          0          0
GigabitEthernet0/1/1        up    up           4%     9%          0          0
GigabitEthernet0/1/2        down  down         0%     0%          0          0
GigabitEthernet0/1/3        *down down         0%     0%          0          0
LoopBack0                   up    up(s)        0%     0%          0          0`,
      "display bgp peer": ` BGP local router ID : 192.0.2.12
 Local AS number : 64500
 Total number of peers : 3                 Peers in established state : 2

  Peer            V          AS  MsgRcvd  MsgSent  OutQ  Up/Down       State PrefRcv
  192.0.2.1       4       64500    88093    88120     0 0065h12m Established     412
  198.51.100.40   4       64502    10233    10219     0 0021h03m Established      24
  203.0.113.20    4       64511        0        0     0 0000h41m        Idle       0`,
      "display arp": `IP ADDRESS      MAC ADDRESS     EXPIRE(M) TYPE        INTERFACE
192.0.2.38      00e0-fc00-5302            I -         GE0/1/0
192.0.2.37      001b-5400-5303  14        D-0         GE0/1/0
198.51.100.40   cc2d-e000-5340  9         D-0         GE0/1/1`,
      "display current-configuration": `#
sysname RTR-LAB-02
#
interface GigabitEthernet0/1/0
 description LAB: CORE-LAB-01
 ip address 192.0.2.38 255.255.255.252
#
bgp 64500
 peer 192.0.2.1 as-number 64500
#
return`,
      "ping 192.0.2.1": `  PING 192.0.2.1: 56  data bytes, press CTRL_C to break
    Reply from 192.0.2.1: bytes=56 Sequence=1 ttl=255 time=2 ms
    Reply from 192.0.2.1: bytes=56 Sequence=2 ttl=255 time=1 ms
    Reply from 192.0.2.1: bytes=56 Sequence=3 ttl=255 time=1 ms

  --- 192.0.2.1 ping statistics ---
    3 packet(s) transmitted
    3 packet(s) received
    0.00% packet loss`,
    },
  },
  "198.51.100.21": {
    prompt: "* SW-LAB-01.1 # ",
    first: "show ports no-refresh",
    commands: {
      "show ports no-refresh": `Port Summary
Port   Display              VLAN Name          Port  Link  Speed  Duplex
#      String               (or # VLANs)       State State Actual Actual
=========================================================================
1      RTR-LAB-01           (3)                E     A     1000   FULL
2      ACESSO-EXEMPLO       LAB-CLIENTES       E     A     1000   FULL
3                           LAB-CLIENTES       E     R
4                           Default            D     R`,
      "show fdb": `MAC                     VLAN Name( Tag)  Age  Flags         Port / Virtual Port List
----------------------------------------------------------------------------------
00:1b:54:00:53:11       LAB-CLIENTES(0100) 0012 d m           1
cc:2d:e0:00:53:30       LAB-CLIENTES(0100) 0003 d m           2`,
      "show configuration": `#
# Module devmgr configuration.
#
configure snmp sysName "SW-LAB-01"
create vlan "LAB-CLIENTES" tag 100
configure vlan LAB-CLIENTES add ports 1 tagged`,
    },
  },
  "198.51.100.10": {
    prompt: "rumvex@LAB-SSH-01:~$ ",
    first: "uptime",
    commands: {
      uptime: " 20:14:02 up 42 days,  3:17,  1 user,  load average: 0.08, 0.05, 0.01",
      "ip -br address": `lo               UNKNOWN        127.0.0.1/8
eth0             UP             198.51.100.10/24`,
      "df -h": `Filesystem      Size  Used Avail Use% Mounted on
/dev/vda1        40G   11G   27G  29% /`,
      ls: "backups  scripts  LEIAME.txt",
    },
  },
};

/** Aba local simulada: nada roda no computador de quem visita. */
export const LOCAL: Device = {
  prompt: "PS C:\\demo> ",
  first: "",
  commands: {
    ipconfig: `Configuração de IP do Windows

Adaptador Ethernet:
   Endereço IPv4. . . . . . . . : 192.0.2.200
   Máscara de Sub-rede . . . .  : 255.255.255.0
   Gateway Padrão. . . . . . .  : 192.0.2.1`,
    "ping 192.0.2.1": `Disparando 192.0.2.1 com 32 bytes de dados:
Resposta de 192.0.2.1: bytes=32 tempo=2ms TTL=255
Resposta de 192.0.2.1: bytes=32 tempo=1ms TTL=255`,
  },
};
