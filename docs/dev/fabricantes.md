# Fabricantes: prompt, configuração e paginação

O que o Rumvex precisa saber de cada equipamento para o nome, o login automático e o backup
funcionarem. Fonte: modelos do [Oxidized](https://github.com/ytti/oxidized/tree/master/lib/oxidized/model)
(lidos em 2026-12-22). Nomes fictícios. Vêm do código, não de teste em
equipamento: confira na documentação do fabricante antes de usar em produção.

| Fabricante | Prompt | Ver a configuração | Tirar a pausa de página |
|---|---|---|---|
| Cisco IOS / IOS-XE | `SW-LAB-01#` | `show running-config` | `terminal length 0` |
| Cisco IOS-XR | `RP/0/RSP0/CPU0:RTR-LAB-01#` | `show running-config` | `terminal length 0` |
| Huawei VRP | `<RTR-LAB-01>` | `display current-configuration` | `screen-length 0 temporary` |
| Huawei OLT (SmartAX) | `OLT-LAB-01>` | `display current-configuration` | `scroll` |
| MikroTik RouterOS | `[noc@RTR LAB 01] >` | `export` |  |
| Ubiquiti EdgeOS / VyOS | `noc@RTR-LAB-01:~$` | `show configuration` | `comando \| no-more` |
| Ubiquiti EdgeSwitch | `(SW-LAB-01) #` | `show running-config` | `terminal length 0` |
| Juniper Junos | `noc@RTR-LAB-01>` | `show configuration` | `set cli screen-length 0` |
| Extreme EXOS | `* SW-LAB-01.1 #` | `show configuration` | `disable clipaging` |
| Fortinet FortiOS | `FW-LAB-01 #` (`$` = só leitura) | `show` | |
| Nokia SR OS | `*A:RTR-LAB-01#` | `admin display-config` | |
| Datacom | `SW-LAB-01#` | `show running-config` | |
| Raisecom | `SW-LAB-01#` | `show running-config` | `terminal page-break disable` |
| ZTE OLT | `OLT-LAB-01#` | `show running-config` | `terminal length 0` |
| VSOL OLT | `OLT-LAB-01#` | `show running-config` | |
| Ciena SAOS | `SW-LAB-01*>` | `configuration show` | `system shell session set more off` |
| HP / Aruba | `SW-LAB-01#` | `show running-config` | |

`disable clipaging` e `screen-length` valem para a sessão ou para o equipamento, conforme a versão:
confira antes de usar.

## Biblioteca de comandos (Ctrl+Shift+K)

Comandos em `src/features/commands/library.ts`; reconhecimento do fabricante em `identify.ts`.
Fontes lidas em 2026-12-22. Conferidos na prática: login e `show configuration` automático no EdgeOS e comandos do Intelbras 2.2.0. Os outros fabricantes somados nessa data ainda não.

| Fabricante | Fonte |
|---|---|
| Intelbras switch | Manuais de CLI oficiais (SG 2404 MR L2+, S-Series, SG 2404 PoE L2+). A sintaxe muda entre as linhas: ver as notas |
| Intelbras versão 2.2.0 (base BDCOM) | [Manual oficial do SG 1002 MR L2+](https://backend.intelbras.com/sites/default/files/2020-06/Manual-do-usuario-SG-1002-MR-L2+-02.20.pdf); `show mac address-table` e `show interface brief` vêm da documentação BDCOM |
| Intelbras OLT 8820i | [Manual oficial](https://backend.intelbras.com/sites/default/files/2023-02/Manual_OLT_8820_I_02-23.pdf) |
| Intelbras OLT G16 | [Guia oficial](https://olts-guias-e-manuais.intelbras.com.br/G16/G16.html) |
| Fortinet | [Guia oficial de troubleshooting](https://docs.fortinet.com/document/fortigate/7.6.0/cli-troubleshooting-cheat-sheet/420966) e [NTC templates](https://github.com/networktocode/ntc-templates) |
| Nokia SR OS | [Referência oficial](https://documentation.nokia.com/sr/22-10/cli-books/CMST%20Command%20Reference%20Guide/cmst-s-commands.html) e NTC templates |
| EdgeOS / VyOS | [Documentação do VyOS](https://docs.vyos.io/en/latest/) e NTC templates (o EdgeOS tem a mesma origem, mas pode variar) |
| Datacom DmOS | Material de treinamento, notas de versão e blog: **não é a referência oficial** |
| ZTE OLT | Páginas de terceiros: **não é a referência oficial** |
| Fiberhome OLT | Cópias de terceiros dos manuais de CLI (AN5116-06B, AN6001-G16) e anotações de provedores: **não é a referência oficial** |

Sem fonte boa, ficaram fora: VSOL, Parks, Intelbras OLT 8820 G e G08.

## Equipamento novo

1. Some uma linha em `src/features/telnet/fleet.test.ts` (login, prompt, pausa e comando).
2. Some o prompt em `outros_fabricantes`, em `crates/rumvex-core/src/prompt.rs`.
3. Rode os testes: o que falhar é o que precisa de ajuste.

Nunca use prompt, nome ou IP de equipamento real nos testes.
