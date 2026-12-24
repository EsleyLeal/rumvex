import type { CredentialGroupInfo, CredentialInfo } from "../../ipc/hosts";

/** Um grupo da lista; `id` `null` = "Sem grupo". */
export interface CredentialSection {
  id: number | null;
  name: string;
  credentials: CredentialInfo[];
}

export const NO_GROUP_NAME = "Sem grupo";

const byName = (a: { name: string }, b: { name: string }) =>
  a.name.localeCompare(b.name, "pt-BR", { sensitivity: "base" });

/**
 * Logins separados por grupo, em ordem de nome; "Sem grupo" por último. `keepEmpty` mantém grupos
 * vazios (Configurações); sem ele, só os que têm login (listas de escolha).
 */
export function groupCredentials(
  credentials: CredentialInfo[],
  groups: CredentialGroupInfo[],
  keepEmpty = false,
): CredentialSection[] {
  const known = new Set(groups.map((g) => g.id));
  const sections: CredentialSection[] = [...groups].sort(byName).map((g) => ({
    id: g.id,
    name: g.name,
    credentials: credentials.filter((c) => c.groupId === g.id).sort(byName),
  }));
  // Grupo que não existe mais (lista desatualizada) cai em "Sem grupo".
  const loose = credentials.filter((c) => c.groupId === null || !known.has(c.groupId)).sort(byName);
  sections.push({ id: null, name: NO_GROUP_NAME, credentials: loose });
  return sections.filter((s) => s.credentials.length > 0 || (keepEmpty && s.id !== null));
}

/** Opções de grupo para um `<select>`: "Sem grupo" (valor "") e os grupos por nome. */
export function groupOptions(groups: CredentialGroupInfo[]): { value: string; label: string }[] {
  return [
    { value: "", label: NO_GROUP_NAME },
    ...[...groups].sort(byName).map((g) => ({ value: String(g.id), label: g.name })),
  ];
}

/** Valor do `<select>` de grupo de volta para id; qualquer coisa fora de um id = sem grupo. */
export function groupIdOf(value: string | undefined): number | null {
  return value && /^\d{1,15}$/.test(value) ? Number(value) : null;
}

/** Tamanho máximo do nome de login (o backend confere de novo). */
const MAX_NAME = 64;

/** Nome livre para a cópia: "Nome (OLT)", "Nome (OLT) 2"... sempre até 64 caracteres. */
export function copyName(name: string, groupName: string, taken: Iterable<string>): string {
  const used = new Set([...taken].map((n) => n.toLowerCase()));
  const suffix = ` (${[...groupName].slice(0, 20).join("")})`;
  const base = [...name].slice(0, MAX_NAME - [...suffix].length - 4).join("") + suffix;
  if (!used.has(base.toLowerCase())) return base;
  for (let n = 2; n < 1000; n++) {
    const candidate = `${base} ${n}`;
    if (!used.has(candidate.toLowerCase())) return candidate;
  }
  return base;
}
