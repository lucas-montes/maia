import type { ModelSettings } from "../../lib/api";

const KNOWN: { provider: ModelSettings["provider"]; baseUrl: string; label: string }[] = [
  { provider: "gemini", baseUrl: "https://generativelanguage.googleapis.com/v1beta", label: "Gemini" },
  { provider: "openai", baseUrl: "https://api.openai.com/v1", label: "OpenAI" },
  { provider: "openrouter", baseUrl: "https://openrouter.ai/api/v1", label: "OpenRouter" },
  // How OpenRouter was declared before it was a provider of its own.
  { provider: "openai", baseUrl: "https://openrouter.ai/api/v1", label: "OpenRouter" },
  { provider: "openai", baseUrl: "http://localhost:11434/v1", label: "Ollama (local)" },
];

/** Who a model is served by, in words. */
export function providerLabel(model: ModelSettings): string {
  // The server cuts these suffixes off before calling, so match the same way:
  // Gemini configs from before the Interactions API end in `/models`, and an
  // OpenAI-style URL may be copied with the endpoint on it.
  let url = (model.baseUrl ?? "").trim().replace(/\/+$/, "");
  url =
    model.provider === "gemini"
      ? url.replace(/\/(models|interactions)$/, "")
      : url.replace(/\/chat\/completions$/, "").replace("//127.0.0.1:", "//localhost:");
  const known = KNOWN.find((p) => p.provider === model.provider && p.baseUrl === url)?.label;
  // An unrecognised URL says which protocol it is spoken to with, not a guess.
  if (known) return known;
  if (model.provider === "gemini") return "Gemini (custom URL)";
  if (model.provider === "openrouter") return "OpenRouter (custom URL)";
  return "OpenAI-compatible";
}
