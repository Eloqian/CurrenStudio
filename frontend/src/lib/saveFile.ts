import { hasTauriRuntime, invokeTauri } from "./transport";

/**
 * Asks where to save and writes the file there. False when the player closed the window.
 * In a browser the file goes to its download folder.
 */
export async function saveJsonFile(name: string, value: unknown): Promise<boolean> {
  const text = JSON.stringify(value, null, 2);
  if (hasTauriRuntime()) return invokeTauri<boolean>("save_json_file", { name, text });
  const url = URL.createObjectURL(new Blob([text], { type: "application/json" }));
  const link = document.createElement("a");
  link.href = url;
  link.download = name;
  link.click();
  URL.revokeObjectURL(url);
  return true;
}
