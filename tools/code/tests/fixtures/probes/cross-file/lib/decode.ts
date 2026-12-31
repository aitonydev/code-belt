export function readJson(text: string): unknown {
  return JSON.parse(text);
}

export function readText(text: string): string {
  return text;
}
