/** Bytes que um code point ocupa em UTF-8. */
function utf8Length(codePoint: number): number {
  if (codePoint < 0x80) return 1;
  if (codePoint < 0x800) return 2;
  if (codePoint < 0x10000) return 3;
  return 4;
}

/** Tamanho de `text` em bytes UTF-8 (sem alocar o buffer codificado). */
export function utf8ByteLength(text: string): number {
  let total = 0;
  for (const char of text) total += utf8Length(char.codePointAt(0) ?? 0);
  return total;
}

/**
 * Fatia `text` em pedaços de no máximo `maxBytes` bytes UTF-8, sem cortar um caractere
 * no meio (acentos e emoji ficam inteiros). Texto vazio devolve lista vazia.
 */
export function splitUtf8(text: string, maxBytes: number): string[] {
  if (maxBytes < 4) throw new Error("maxBytes precisa ser pelo menos 4");
  const chunks: string[] = [];
  let current = "";
  let currentBytes = 0;
  // `for...of` percorre code points: um emoji (par substituto) vem inteiro.
  for (const char of text) {
    const bytes = utf8Length(char.codePointAt(0) ?? 0);
    if (currentBytes + bytes > maxBytes) {
      chunks.push(current);
      current = "";
      currentBytes = 0;
    }
    current += char;
    currentBytes += bytes;
  }
  if (current) chunks.push(current);
  return chunks;
}
