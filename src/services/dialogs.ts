import { open } from "@tauri-apps/plugin-dialog";

function toList(result: string | string[] | null): string[] {
  if (!result) return [];
  return Array.isArray(result) ? result : [result];
}

export async function pickFiles(): Promise<string[]> {
  return toList(await open({ multiple: true, directory: false, title: "Choose files" }));
}

export async function pickFolders(): Promise<string[]> {
  return toList(await open({ multiple: true, directory: true, title: "Choose folders" }));
}

export async function pickFolder(title = "Choose a folder"): Promise<string | null> {
  const result = await open({ multiple: false, directory: true, title });
  return typeof result === "string" ? result : null;
}

export async function pickDocuments(): Promise<string[]> {
  return toList(
    await open({
      multiple: true,
      directory: false,
      title: "Choose documents",
      filters: [{ name: "Documents", extensions: ["pdf", "txt", "md", "markdown", "csv", "log", "json"] }],
    }),
  );
}
