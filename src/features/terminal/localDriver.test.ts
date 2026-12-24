import { describe, expect, it } from "vitest";

import { exitNotice, WSL_HELP } from "./localDriver";

describe("exitNotice", () => {
  it("PowerShell e cmd: só o código, como antes", () => {
    expect(exitNotice("powershell", 1, 100)).toBe("processo encerrado (código 1)");
    expect(exitNotice("cmd", null, 100)).toBe("processo encerrado");
  });

  it("Linux que cai com erro logo ao abrir: explica como instalar o WSL", () => {
    expect(exitNotice("wsl", 1, 800)).toBe(`processo encerrado (código 1). ${WSL_HELP}`);
  });

  it("Linux encerrado normalmente ou depois de usar: sem a ajuda", () => {
    expect(exitNotice("wsl", 0, 800)).toBe("processo encerrado (código 0)");
    expect(exitNotice("wsl", 1, 60_000)).toBe("processo encerrado (código 1)");
  });
});
