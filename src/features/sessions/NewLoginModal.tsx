import type { CredentialGroupInfo } from "../../ipc/hosts";
import type { FormField } from "../../shared/FormModal";
import { groupIdOf, groupOptions } from "../credentials/groups";
import { VAULT_NAME } from "../../shared/platform";

/** Campos de um login novo. Senhas em branco não são salvas. */
export const NEW_LOGIN_FIELDS: FormField[] = [
  { name: "name", label: "Nome (ex.: Cliente Cisco)", type: "text", maxLength: 64 },
  { name: "username", label: "Usuário", type: "text", maxLength: 128 },
  { name: "password", label: "Senha", type: "password" },
  { name: "enable", label: "Senha do enable (opcional)", type: "password" },
  {
    name: "afterLogin",
    label: "Comando depois de entrar (opcional, só leitura: show run, export)",
    type: "text",
    maxLength: 200,
  },
];

/** Campos do login novo com a escolha do grupo (valor "" = sem grupo). */
export function newLoginFields(groups: CredentialGroupInfo[], group = ""): FormField[] {
  return [
    ...NEW_LOGIN_FIELDS,
    {
      name: "group",
      label: "Grupo",
      type: "select",
      initial: group,
      options: groupOptions(groups),
    },
  ];
}

export const NEW_LOGIN_MESSAGE = `As senhas ficam no ${VAULT_NAME} e não vão no CSV de sessões; o arquivo de credenciais (.npcred) leva as senhas criptografadas com a senha que você escolher. Deixe em branco o que não quiser salvar.`;

/** Monta o pedido: nome e usuário sem espaços nas pontas, senha vazia = não salvar. */
export function newLoginRequest(values: Record<string, string>) {
  return {
    name: (values.name ?? "").trim(),
    username: (values.username ?? "").trim(),
    password: values.password ? values.password : null,
    enable: values.enable ? values.enable : null,
    afterLogin: (values.afterLogin ?? "").trim() || null,
    groupId: groupIdOf(values.group),
  };
}
