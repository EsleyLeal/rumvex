import { installMock } from "./mock";

// O backend simulado precisa existir antes de o app carregar; depois entra a tela real, igual.
installMock();
void import("../src/main");
