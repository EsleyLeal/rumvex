import { describe, expect, it } from "vitest";
import { isTerminalReply } from "./replies";

describe("respostas automáticas do terminal", () => {
  it("posição do cursor, tipo do terminal, estado e foco não contam como digitação", () => {
    for (const reply of [
      "\x1b[24;80R",
      "\x1b[?1;2c",
      "\x1b[>0;276;0c",
      "\x1b[0n",
      "\x1b[I",
      "\x1b[O",
    ]) {
      expect(isTerminalReply(reply)).toBe(true);
    }
    expect(isTerminalReply("\x1b[1;1R\x1b[?1;2c")).toBe(true);
  });

  it("teclas do usuário contam", () => {
    for (const key of [
      "a",
      "\r",
      "\x1b[A",
      "\x1b[3~",
      "\x03",
      "\x1b",
      "show run\r",
      "\x1b[200~x",
    ]) {
      expect(isTerminalReply(key)).toBe(false);
    }
  });
});
