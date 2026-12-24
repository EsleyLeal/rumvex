import { Channel, invoke } from "@tauri-apps/api/core";

/** Aviso do chat (espelha `ChatEvent`): só o nome do arquivo, nunca o caminho. */
export type ChatEvent = { kind: "downloaded"; id: number; name: string };

/**
 * Abre (ou traz para a frente) o chat do Claude numa janela isolada, ao lado do Rumvex.
 * O endereço é fixo no backend. `onEvent` recebe os avisos (ex.: download concluído).
 */
export function openChat(onEvent: (event: ChatEvent) => void): Promise<void> {
  const channel = new Channel<ChatEvent>(onEvent);
  return invoke<void>("chat_open", { onEvent: channel });
}

/** Mostra o arquivo baixado no Explorer (só pelo número; o caminho fica no backend). */
export function showChatDownload(id: number): Promise<void> {
  return invoke<void>("chat_show_download", { id });
}
