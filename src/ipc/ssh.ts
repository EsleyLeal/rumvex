import { Channel, invoke } from "@tauri-apps/api/core";

import type { HistoryStatus } from "./history";
import type { CredentialInfo } from "./hosts";
import type { ExitInfo, SessionId } from "./session";

/** Espelha `SshPrepared` de `src-tauri/src/commands/ssh.rs`. */
export interface SshPrepared {
  /** Endereço normalizado (igual ao salvo). */
  address: string;
  port: number;
  hostId: number | null;
  description: string | null;
  /** Credencial do host, **sem senha**. */
  credential: CredentialInfo | null;
  /** Sem senha salva: mostrar o diálogo de login. */
  needsLogin: boolean;
  /** Usuário para pré-preencher o login. */
  suggestedUsername: string | null;
  legacyAlgorithms: boolean;
}

/** Login digitado no diálogo. Só é salvo depois de autenticar. */
export interface LoginInput {
  username: string;
  /** Senha do login ou, com `keyPath`, a senha da chave (vazia = chave sem senha). */
  password: string;
  /** Salvar a senha no cofre do Windows (vale para todos os hosts da credencial). */
  save: boolean;
  /** Entrar com a chave privada deste arquivo. Só o caminho: quem lê é o backend. */
  keyPath?: string;
}

/** Espelha `SshEvent` (campo `type`). */
export type SshEvent =
  | {
      type: "hostKeyPrompt";
      promptId: number;
      address: string;
      port: number;
      /** Ex.: `ssh-ed25519`. */
      algorithm: string;
      /** Formato do OpenSSH: `SHA256:...`. */
      fingerprint: string;
      /** Chave que será substituída ("É outro equipamento"); `null` = primeira conexão. */
      previousFingerprint: string | null;
    }
  | { type: "hostKeyPromptClosed"; promptId: number }
  /**
   * O equipamento só aceita algoritmos legados (`kind`: kex, cipher…). Responder com
   * `answerHostKey(promptId, aceita)`; fecha com `hostKeyPromptClosed`. A senha não volta.
   */
  | {
      type: "legacyPrompt";
      promptId: number;
      kind: string;
      /** O IP já tem host key registrada: já conectou com algoritmos modernos. */
      known: boolean;
    }
  | { type: "nameDetected"; name: string }
  /**
   * Prompt genérico (`Router#`) e host sem nome: oferecer um campo para o nome. `suggestion` =
   * nome visto depois na sessão; pode ser de outro equipamento, só vale com clique.
   */
  | { type: "nameNeeded"; suggestion: string | null }
  /** O prompt mudou e o nome salvo foi digitado. Responder com `resolveHostName`. */
  | { type: "nameDiffers"; saved: string; detected: string }
  /** Histórico de sessão: sinal na aba. */
  | { type: "historyStatus"; status: HistoryStatus };

/** Espelha `OpenedSsh`. */
export interface OpenedSsh {
  sessionId: SessionId;
  address: string;
  port: number;
  hostId: number | null;
  /** Description atual; o nome detectado chega depois por `nameDetected`. */
  description: string | null;
  /** Conectou, mas não deu para salvar host/credencial. */
  saveFailed: boolean;
}

export interface OpenSshSessionOptions {
  address: string;
  /** Padrão 22. */
  port?: number;
  /** Ausente = usar a credencial salva (erro `loginRequired` se não houver senha). */
  login?: LoginInput;
  /**
   * Login salvo escolhido no diálogo (só o número; a senha vem do cofre no backend). Vira o
   * login do host depois de autenticar. Não combina com `login`.
   */
  credentialId?: number;
  /** Ausente = o salvo no host. Informado = passa a valer para o host. */
  legacyAlgorithms?: boolean;
  /** "É outro equipamento": pergunta a chave nova em vez de bloquear. Exige `login`. */
  replaceEquipment?: boolean;
  cols: number;
  rows: number;
  /** Lote de saída crua do terminal, na ordem. */
  onOutput: (bytes: Uint8Array) => void;
  /** Fim da sessão; chamado uma vez, depois do último lote. */
  onExit: (info: ExitInfo) => void;
  /** Pergunta de host key, fechamento dela e nome detectado. */
  onEvent: (event: SshEvent) => void;
}

/** Host e credencial salvos para o endereço: decide se a UI pede login. */
export function prepareSsh(address: string, port?: number): Promise<SshPrepared> {
  return invoke<SshPrepared>("ssh_prepare", { address, port: port ?? null });
}

/**
 * Conecta por SSH e abre a sessão. Enquanto a Promise não resolve, `onEvent` pode pedir a
 * confirmação de uma host key nova (responder com `answerHostKey`).
 */
export function openSshSession(options: OpenSshSessionOptions): Promise<OpenedSsh> {
  const onOutput = new Channel<ArrayBuffer>((buffer) => {
    options.onOutput(new Uint8Array(buffer));
  });
  const onExit = new Channel<ExitInfo>((info) => {
    options.onExit(info);
  });
  const onEvent = new Channel<SshEvent>((event) => {
    options.onEvent(event);
  });
  return invoke<OpenedSsh>("session_open_ssh", {
    request: {
      address: options.address,
      port: options.port ?? null,
      login: options.login ?? null,
      credentialId: options.credentialId ?? null,
      legacyAlgorithms: options.legacyAlgorithms ?? null,
      replaceEquipment: options.replaceEquipment ?? false,
      cols: options.cols,
      rows: options.rows,
    },
    onOutput,
    onExit,
    onEvent,
  });
}

/** Caminhos das chaves privadas na pasta `.ssh` do usuário, para escolher no login. */
export function listSshKeyFiles(): Promise<string[]> {
  return invoke<string[]>("ssh_key_files");
}

/** Resposta à pergunta de host key. Só sim/não: o backend grava a chave que ele mesmo viu. */
export function answerHostKey(promptId: number, accept: boolean): Promise<void> {
  return invoke<void>("ssh_host_key_answer", { promptId, accept });
}
