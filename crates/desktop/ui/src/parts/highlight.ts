// Code colours. The highlighter is loaded with the first code block, not at start.
const names: Record<string, string> = { js: "javascript", jsx: "javascript", mjs: "javascript", ts: "typescript", tsx: "typescript", py: "python", rs: "rust", sh: "bash", shell: "bash", zsh: "bash", ps1: "powershell", pwsh: "powershell", html: "xml", svg: "xml", vue: "xml", yml: "yaml", cs: "csharp", "c++": "cpp", h: "cpp", hpp: "cpp", cc: "cpp", kt: "kotlin", rb: "ruby", md: "markdown", toml: "ini", jsonc: "json", golang: "go" };

let loaded: Promise<typeof import("highlight.js/lib/common")> | null = null;

export async function highlight(text: string, lang: string): Promise<string | null> {
  if (text.length > 60_000) return null;
  const hljs = (await (loaded ??= import("highlight.js/lib/common"))).default;
  const name = names[lang.toLowerCase()] ?? lang.toLowerCase();
  return hljs.getLanguage(name) ? hljs.highlight(text, { language: name, ignoreIllegals: true }).value : null;
}

export const langOf = (path: string) => path.split(".").pop() ?? "";
