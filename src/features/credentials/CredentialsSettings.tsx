import { useRef, useState, type ReactNode } from "react";

import { isCommandError } from "../../ipc/error";
import {
  createCredential,
  createCredentialGroup,
  deleteCredential,
  deleteCredentialGroup,
  duplicateCredential,
  renameCredentialGroup,
  setCredentialAfterLogin,
  setCredentialGroup,
  setCredentialSecret,
  setCredentialTelnet,
  updateCredential,
  type CredentialInfo,
  type SessionsTree,
} from "../../ipc/hosts";
import { FormModal, type FormField } from "../../shared/FormModal";
import { Modal } from "../../shared/Modal";
import {
  ExportCredentialsModal,
  ImportCredentialsModal,
  importSummary,
} from "../sessions/CredentialsTransfer";
import { EyeIcon } from "../sessions/EyeIcon";
import { MAX_IMPORT_BYTES } from "../sessions/importCsv";
import { NEW_LOGIN_MESSAGE, newLoginFields, newLoginRequest } from "../sessions/NewLoginModal";
import { readPref, writePref } from "../sessions/panelPrefs";
import { hostsUsingCredential } from "../sessions/tree";
import { copyName, groupCredentials, groupIdOf, groupOptions, NO_GROUP_NAME } from "./groups";
import { VAULT_NAME } from "../../shared/platform";

const messageOf = (error: unknown) => (isCommandError(error) ? error.message : "erro inesperado");
const plural = (n: number, um: string, varios: string) => `${n} ${n === 1 ? um : varios}`;

interface Dialog {
  title: string;
  message?: ReactNode;
  fields?: FormField[];
  submitLabel: string;
  danger?: boolean;
  run: (values: Record<string, string>) => Promise<void>;
}

interface CredentialsSettingsProps {
  tree: SessionsTree;
  /** Algo mudou no banco: recarregar. */
  onChanged: () => void;
}

/**
 * Logins salvos, organizados em grupos (ex.: "OLT", "Cisco"). Nenhuma senha passa por aqui: a tela
 * só sabe se há senha salva. Copiar um login para outro grupo copia as senhas no backend.
 */
export function CredentialsSettings({ tree, onChanged }: CredentialsSettingsProps) {
  const [selected, setSelected] = useState<number | null>(null);
  const [dialog, setDialog] = useState<Dialog | null>(null);
  const [dialogError, setDialogError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [notice, setNotice] = useState<{ title: string; message: ReactNode } | null>(null);
  /** Esconde nome e usuário (ex.: ao compartilhar a tela). */
  const [hide, setHide] = useState(() => readPref("hideCredentials"));
  const [transfer, setTransfer] = useState<
    { kind: "export" } | { kind: "import"; fileName: string; data: Uint8Array } | null
  >(null);
  const fileInput = useRef<HTMLInputElement>(null);

  const groups = tree.credentialGroups;
  const sections = groupCredentials(tree.credentials, groups, true);

  const open = (next: Dialog) => {
    setDialogError(null);
    setDialog(next);
  };

  const submit = (values: Record<string, string>) => {
    if (!dialog || busy) return;
    setBusy(true);
    dialog
      .run(values)
      .then(() => {
        setDialog(null);
        onChanged();
      })
      .catch((error: unknown) => setDialogError(messageOf(error)))
      .finally(() => setBusy(false));
  };

  const newLogin = (group = "") =>
    open({
      title: "Novo login",
      message: NEW_LOGIN_MESSAGE,
      fields: newLoginFields(groups, group),
      submitLabel: "Salvar",
      run: async (values) => {
        const created = await createCredential(newLoginRequest(values));
        setSelected(created.id);
      },
    });

  const newGroup = () =>
    open({
      title: "Novo grupo",
      message: "Só organiza a lista (ex.: OLT, Cisco, Clientes). Nada muda nos logins.",
      fields: [{ name: "name", label: "Nome do grupo", type: "text", maxLength: 64 }],
      submitLabel: "Criar",
      run: async (values) => {
        await createCredentialGroup((values.name ?? "").trim());
      },
    });

  const renameGroup = (id: number, name: string) =>
    open({
      title: `Renomear o grupo “${name}”`,
      fields: [{ name: "name", label: "Nome", type: "text", initial: name, maxLength: 64 }],
      submitLabel: "Salvar",
      run: async (values) => {
        await renameCredentialGroup(id, (values.name ?? "").trim());
      },
    });

  const removeGroup = (id: number, name: string, count: number) =>
    open({
      title: `Apagar o grupo “${name}”?`,
      message:
        count > 0
          ? `${plural(count, "login vai", "logins vão")} para “${NO_GROUP_NAME}”. Nenhum login nem senha é apagado.`
          : "O grupo está vazio.",
      submitLabel: "Apagar grupo",
      danger: true,
      run: async () => {
        await deleteCredentialGroup(id);
      },
    });

  const edit = (credential: CredentialInfo) => {
    const count = hostsUsingCredential(tree, credential.id).length;
    open({
      title: `Editar “${credential.name}”`,
      message: (
        <>
          <p>
            Usado por {plural(count, "host", "hosts")}. As senhas ficam no {VAULT_NAME}: em branco,
            continua a salva.
          </p>
          {count > 0 && (
            <p className="muted small">
              Senha nova vale para todos esses hosts; nos SSH, uma senha errada conta uma falha de
              login em cada um.
            </p>
          )}
          {credential.keyPath && (
            <p className="muted small">
              Entra com a chave SSH {credential.keyPath}. A senha da chave é pedida ao conectar, e
              não aqui.
            </p>
          )}
          {!credential.telnet && !credential.keyPath && (
            <p className="muted small">
              “Usar no Telnet”: a senha passa legível pela rede. Libere só logins feitos para isso
              (ex.: o dos clientes), nunca a sua senha pessoal da rede corporativa.
            </p>
          )}
        </>
      ),
      fields: [
        { name: "name", label: "Nome", type: "text", initial: credential.name, maxLength: 64 },
        {
          name: "username",
          label: "Usuário",
          type: "text",
          initial: credential.username,
          maxLength: 128,
        },
        ...(credential.keyPath
          ? []
          : [
              {
                name: "password",
                label: credential.hasPassword ? "Senha nova (em branco = manter)" : "Senha",
                type: "password" as const,
              },
            ]),
        {
          name: "enable",
          label: credential.hasEnable
            ? "Senha do enable nova (em branco = manter)"
            : "Senha do enable (opcional)",
          type: "password",
        },
        {
          name: "afterLogin",
          label: "Comando depois de entrar (só leitura, ex.: show run, export)",
          type: "text",
          initial: credential.afterLogin ?? "",
          maxLength: 200,
        },
        {
          name: "group",
          label: "Grupo",
          type: "select",
          initial: credential.groupId === null ? "" : String(credential.groupId),
          options: groupOptions(groups),
        },
        ...(credential.keyPath
          ? []
          : [
              {
                name: "telnet",
                label: "Usar no Telnet (entra sozinho)",
                type: "select" as const,
                initial: credential.telnet ? "sim" : "nao",
                options: [
                  { value: "sim", label: "Sim" },
                  { value: "nao", label: "Não" },
                ],
              },
            ]),
      ],
      submitLabel: "Salvar",
      run: async (values) => {
        const id = credential.id;
        // O que pode ser recusado (comando, nome repetido) vai antes das senhas: um erro não deixa
        // senha nova gravada com a tela dizendo que nada foi salvo.
        const afterLogin = (values.afterLogin ?? "").trim() || null;
        if (afterLogin !== credential.afterLogin) await setCredentialAfterLogin(id, afterLogin);
        const name = (values.name ?? "").trim();
        const username = (values.username ?? "").trim();
        if (name !== credential.name || username !== credential.username) {
          await updateCredential(id, name, username);
        }
        const groupId = groupIdOf(values.group);
        if (groupId !== credential.groupId) await setCredentialGroup(id, groupId);
        const telnet = credential.keyPath ? credential.telnet : values.telnet === "sim";
        if (telnet !== credential.telnet) await setCredentialTelnet(id, telnet);
        if (values.password) await setCredentialSecret(id, "password", values.password);
        if (values.enable) await setCredentialSecret(id, "enable", values.enable);
      },
    });
  };

  const copy = (credential: CredentialInfo) => {
    const target = groups.find((g) => g.id !== credential.groupId) ?? null;
    const taken = tree.credentials.map((c) => c.name);
    open({
      title: `Copiar “${credential.name}” para outro grupo`,
      message: (
        <>
          <p>
            A cópia tem o mesmo usuário e as mesmas senhas, copiadas direto no {VAULT_NAME}: elas
            não aparecem nesta tela.
          </p>
          <p className="muted small">
            Cada cópia é independente: trocar a senha ou o comando de uma não muda a outra. Use para
            ter, por exemplo, o mesmo login sem o “show run” num grupo de OLTs.
          </p>
          {!credential.telnet && (
            <p className="warning-text small">
              Este login não é liberado para Telnet: pode ser a sua senha pessoal. Trocar ou apagar
              a original não muda as cópias — lembre de atualizar cada uma.
            </p>
          )}
        </>
      ),
      fields: [
        {
          name: "group",
          label: "Grupo da cópia",
          type: "select",
          initial: target ? String(target.id) : "",
          options: groupOptions(groups),
        },
        {
          name: "name",
          label: "Nome da cópia",
          type: "text",
          initial: copyName(credential.name, target?.name ?? "cópia", taken),
          maxLength: 64,
        },
        {
          name: "afterLogin",
          label: "Comando depois de entrar (em branco = nenhum)",
          type: "text",
          initial: "",
          maxLength: 200,
        },
      ],
      submitLabel: "Copiar",
      run: async (values) => {
        const created = await duplicateCredential(
          credential.id,
          (values.name ?? "").trim(),
          groupIdOf(values.group),
          (values.afterLogin ?? "").trim() || null,
        );
        setSelected(created.id);
      },
    });
  };

  const remove = (credential: CredentialInfo) => {
    const count = hostsUsingCredential(tree, credential.id).length;
    open({
      title: `Apagar o login “${credential.name}”?`,
      message:
        `O usuário e as senhas saem do Rumvex e do ${VAULT_NAME}.` +
        (count > 0
          ? ` ${plural(count, "host fica", "hosts ficam")} sem login e ${
              count === 1 ? "pede" : "pedem"
            } de novo na próxima conexão.`
          : ""),
      submitLabel: "Apagar",
      danger: true,
      run: async () => {
        await deleteCredential(credential.id);
        setSelected(null);
      },
    });
  };

  return (
    <div className="cred-settings">
      <div className="cred-toolbar">
        <button type="button" onClick={() => newLogin()}>
          + Novo login
        </button>
        <button type="button" onClick={newGroup}>
          + Novo grupo
        </button>
        <span className="cred-toolbar-gap" />
        {tree.credentials.length > 0 && (
          <button
            type="button"
            title="Leva os logins escolhidos, com as senhas criptografadas, para outro PC"
            onClick={() => setTransfer({ kind: "export" })}
          >
            Exportar…
          </button>
        )}
        <button
          type="button"
          title="Importa um arquivo .npcred exportado por outro Rumvex"
          onClick={() => fileInput.current?.click()}
        >
          Importar…
        </button>
        <button
          type="button"
          className="eye"
          aria-pressed={hide}
          aria-label={hide ? "Mostrar nomes" : "Esconder nomes"}
          title={hide ? "Mostrar nomes" : "Esconder nomes (ao compartilhar a tela)"}
          onClick={() => {
            writePref("hideCredentials", !hide);
            setHide(!hide);
          }}
        >
          <EyeIcon crossed={hide} />
        </button>
        <input
          ref={fileInput}
          type="file"
          accept=".npcred"
          hidden
          aria-label="Arquivo de credenciais para importar"
          onChange={(event) => {
            const file = event.target.files?.[0];
            event.target.value = "";
            if (!file) return;
            if (file.size > MAX_IMPORT_BYTES) {
              setNotice({
                title: "Não deu para importar",
                message: "O arquivo é grande demais (máximo 1 MB).",
              });
              return;
            }
            void file
              .arrayBuffer()
              .then((buffer) =>
                setTransfer({ kind: "import", fileName: file.name, data: new Uint8Array(buffer) }),
              );
          }}
        />
      </div>

      {sections.length === 0 && (
        <p className="muted small">
          Nenhum login salvo. Crie um aqui ou conecte num equipamento: o Rumvex pergunta o login.
        </p>
      )}

      <div className="cred-list">
        {sections.map((section) => (
          <section key={section.id ?? "sem-grupo"} className="cred-group">
            <div className="cred-group-title">
              <strong>{section.name}</strong>
              <span className="muted small"> ({section.credentials.length})</span>
              {section.id !== null && (
                <span className="cred-group-actions">
                  <button
                    type="button"
                    className="link small"
                    onClick={() => newLogin(String(section.id))}
                  >
                    + login
                  </button>
                  <button
                    type="button"
                    className="link small"
                    onClick={() => renameGroup(section.id ?? 0, section.name)}
                  >
                    Renomear
                  </button>
                  <button
                    type="button"
                    className="link small danger-text"
                    onClick={() =>
                      removeGroup(section.id ?? 0, section.name, section.credentials.length)
                    }
                  >
                    Apagar grupo
                  </button>
                </span>
              )}
            </div>
            {section.credentials.length === 0 && (
              <p className="muted small cred-empty">
                Vazio. Crie um login aqui ou use “Copiar para grupo” num login de outro grupo.
              </p>
            )}
            {section.credentials.map((credential) => (
              <div key={credential.id}>
                <button
                  type="button"
                  className={selected === credential.id ? "tree-row selected" : "tree-row"}
                  aria-pressed={selected === credential.id}
                  onClick={() => setSelected(selected === credential.id ? null : credential.id)}
                >
                  <span className="tree-label">
                    {hide ? "••••••••" : credential.name}
                    {!hide && credential.name !== credential.username && (
                      <span className="muted"> ({credential.username})</span>
                    )}
                  </span>
                  <span className="muted small">
                    {credential.keyPath
                      ? "chave SSH"
                      : credential.hasPassword
                        ? "senha salva"
                        : "sem senha"}
                    {credential.hasEnable && " · enable"}
                    {credential.telnet && " · telnet"}
                    {credential.afterLogin && ` · ${credential.afterLogin}`}
                  </span>
                </button>
                {selected === credential.id && (
                  <div className="cred-actions">
                    <button type="button" onClick={() => edit(credential)}>
                      Editar
                    </button>
                    <button
                      type="button"
                      title="Mesmo usuário e senhas em outro grupo, com outro comando"
                      onClick={() => copy(credential)}
                    >
                      Copiar para grupo…
                    </button>
                    <button type="button" onClick={() => remove(credential)}>
                      Apagar
                    </button>
                  </div>
                )}
              </div>
            ))}
          </section>
        ))}
      </div>

      {transfer?.kind === "export" && (
        <ExportCredentialsModal
          credentials={tree.credentials}
          onCancel={() => setTransfer(null)}
          onDone={(info) => {
            setTransfer(null);
            setNotice({
              title: "Credenciais exportadas",
              message: (
                <p>
                  {plural(info.credentials, "credencial salva", "credenciais salvas")} em Downloads,
                  no arquivo <strong>{info.fileName}</strong>. Passe a senha do arquivo à pessoa
                  falando, nunca junto com ele, e apague o arquivo depois de importar.
                </p>
              ),
            });
          }}
        />
      )}

      {transfer?.kind === "import" && (
        <ImportCredentialsModal
          fileName={transfer.fileName}
          data={transfer.data}
          onCancel={() => setTransfer(null)}
          onDone={(info) => {
            setTransfer(null);
            setNotice({ title: "Credenciais importadas", message: <p>{importSummary(info)}</p> });
            onChanged();
          }}
        />
      )}

      {notice && (
        <Modal title={notice.title} onCancel={() => setNotice(null)} scope="window">
          <div className="form">
            <div className="form-message">{notice.message}</div>
            <div className="actions">
              <button type="button" className="primary" autoFocus onClick={() => setNotice(null)}>
                Entendi
              </button>
            </div>
          </div>
        </Modal>
      )}

      {dialog && (
        <FormModal
          key={dialog.title}
          busy={busy}
          title={dialog.title}
          message={dialog.message}
          fields={dialog.fields}
          submitLabel={dialog.submitLabel}
          danger={dialog.danger}
          error={dialogError}
          onSubmit={submit}
          onCancel={() => {
            if (!busy) setDialog(null);
          }}
        />
      )}
    </div>
  );
}
