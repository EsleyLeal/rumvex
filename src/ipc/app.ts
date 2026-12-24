import { invoke } from "@tauri-apps/api/core";

/** Espelha `AppInfo` de `src-tauri/src/commands/app.rs` (serde camelCase). */
export interface AppInfo {
  name: string;
  version: string;
  coreVersion: string;
}

/** Wrapper tipado do comando `app_info`. Componentes nunca chamam `invoke` direto. */
export function getAppInfo(): Promise<AppInfo> {
  return invoke<AppInfo>("app_info");
}
