/** Where on-demand AI models are downloaded from. Shared by the model manager and auto transcript. */
export const DEFAULT_MODELS_BASE_URL = "https://wandel.meghrazchi.com";
export const MODELS_BASE_URL_KEY = "wandel_ai_models_base_url_v1";

export function getModelsBaseUrl(): string {
  try {
    const raw = localStorage.getItem(MODELS_BASE_URL_KEY);
    if (raw && raw.trim()) return raw.trim();
  } catch {
    // Storage can be unavailable; the default still works.
  }
  return DEFAULT_MODELS_BASE_URL;
}
