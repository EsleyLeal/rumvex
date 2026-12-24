/** App rodando no Linux (WebKitGTK). O texto do navegador basta: só muda menu e textos. */
export const IS_LINUX = navigator.userAgent.includes("Linux");

/** Nome do cofre de senhas do sistema, para usar depois de "no", "do" ou "o". */
export const VAULT_NAME = IS_LINUX ? "cofre de senhas do sistema" : "Cofre do Windows";
