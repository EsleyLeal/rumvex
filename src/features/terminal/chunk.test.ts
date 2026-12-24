import { describe, expect, it } from "vitest";
import { splitUtf8, utf8ByteLength } from "./chunk";

const bytes = (text: string) => new TextEncoder().encode(text).length;

describe("utf8ByteLength", () => {
  it("bate com o TextEncoder", () => {
    for (const texto of ["", "abc", "ação", "🙂", "show run ç 🙂\n"]) {
      expect(utf8ByteLength(texto)).toBe(bytes(texto));
    }
  });
});

describe("splitUtf8", () => {
  it("texto pequeno vira um pedaço só; vazio vira lista vazia", () => {
    expect(splitUtf8("show run", 64)).toEqual(["show run"]);
    expect(splitUtf8("", 64)).toEqual([]);
  });

  it("respeita o limite em bytes, não em caracteres", () => {
    const partes = splitUtf8("ç".repeat(10), 5); // ç = 2 bytes
    expect(partes).toEqual(["çç", "çç", "çç", "çç", "çç"]);
    partes.forEach((parte) => expect(bytes(parte)).toBeLessThanOrEqual(5));
  });

  it("não corta emoji (4 bytes, par substituto) na fronteira", () => {
    const texto = "ab🙂cd🙂";
    const partes = splitUtf8(texto, 5);
    expect(partes.join("")).toBe(texto);
    partes.forEach((parte) => {
      expect(bytes(parte)).toBeLessThanOrEqual(5);
      expect(parte).not.toMatch(/[\uD800-\uDBFF]$/); // não termina com meio emoji
    });
  });

  it("colagem grande: pedaços ≤ 64 KB e conteúdo preservado", () => {
    const texto = "linha de config ção 🙂\n".repeat(10_000);
    const partes = splitUtf8(texto, 64 * 1024);
    expect(partes.length).toBeGreaterThan(1);
    expect(partes.join("")).toBe(texto);
    partes.forEach((parte) => expect(bytes(parte)).toBeLessThanOrEqual(64 * 1024));
  });
});
