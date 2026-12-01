import { isTauri } from "./api";

type Filter = { name: string; extensions: string[] };

/** Native "Save as" dialog. Browser dev mode falls back to a path prompt. */
export async function pickSavePath(defaultName: string, filters: Filter[]): Promise<string | null> {
  if (isTauri()) {
    const { save } = await import("@tauri-apps/plugin-dialog");
    return (await save({ defaultPath: defaultName, filters })) ?? null;
  }
  return window.prompt("Đường dẫn lưu tệp (chế độ phát triển):", `/tmp/${defaultName}`);
}

export async function pickOpenPath(filters: Filter[]): Promise<string | null> {
  if (isTauri()) {
    const { open } = await import("@tauri-apps/plugin-dialog");
    const r = await open({ multiple: false, directory: false, filters });
    return typeof r === "string" ? r : null;
  }
  return window.prompt("Đường dẫn tệp (chế độ phát triển):", "/tmp/");
}

export async function pickDirectory(): Promise<string | null> {
  if (isTauri()) {
    const { open } = await import("@tauri-apps/plugin-dialog");
    const r = await open({ directory: true, multiple: false });
    return typeof r === "string" ? r : null;
  }
  return window.prompt("Thư mục (chế độ phát triển):", "/tmp/");
}

export const SPREADSHEET: Filter[] = [
  { name: "Excel", extensions: ["xlsx"] },
  { name: "CSV", extensions: ["csv"] },
];
