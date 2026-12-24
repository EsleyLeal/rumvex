import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import { App } from "./app/App";
import "./app/App.css";
import { applyUiTheme, readUiTheme, UI_THEME_KEY } from "./app/uiTheme";
import { TREE_DRAG_TYPE } from "./features/sessions/SessionsPanel";
import { TAB_DRAG_TYPE } from "./features/tabs/tabsReducer";

const root = document.getElementById("root");
if (!root) throw new Error("Elemento #root não encontrado");

// Tema da interface antes do primeiro desenho: sem piscar o tema padrão ao abrir.
applyUiTheme(readUiTheme());
// Trocou em outra janela do Rumvex (outro monitor): esta acompanha.
window.addEventListener("storage", (event) => {
  if (event.key === UI_THEME_KEY) applyUiTheme(readUiTheme());
});

// Nada vindo de fora (arquivo, link, texto) é solto na janela: sem isto o webview abriria o
// link ou o arquivo no lugar do app (o drop nativo do Tauri fica desligado para o arrastar da
// árvore funcionar), ou o texto cairia no terminal. Só o arrastar da árvore e das abas passa.
for (const type of ["dragover", "drop"] as const) {
  window.addEventListener(type, (event) => {
    const types = event.dataTransfer?.types;
    if (types?.includes(TREE_DRAG_TYPE) || types?.includes(TAB_DRAG_TYPE)) return;
    event.preventDefault();
    if (event.dataTransfer) event.dataTransfer.dropEffect = "none";
  });
}

// A fonte do terminal precisa estar carregada antes de o xterm medir as letras; se falhar, o
// terminal usa a fonte reserva.
void Promise.allSettled([
  document.fonts.load('500 11px "Ubuntu Mono"'),
  document.fonts.load('700 11px "Ubuntu Mono"'),
]).then(() =>
  createRoot(root).render(
    <StrictMode>
      <App />
    </StrictMode>,
  ),
);
