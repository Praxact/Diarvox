#!/usr/bin/env node
// Builds the bundled LLM provider catalog from a Models.dev snapshot.
//
// The app never fetches this at runtime: the generated asset is committed and
// embedded with `include_str!`. Run this script only when refreshing providers.
//
// Usage:
//   node scripts/generate-llm-providers.mjs
//   node scripts/generate-llm-providers.mjs --input C:\path\api.json
//   node scripts/generate-llm-providers.mjs --fetch
//
// Without --input the script reads `%TEMP%\models-dev-api.json`. If that file
// is missing it downloads https://models.dev/api.json once and caches it there.

import { mkdir, readFile, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const REPO_ROOT = resolve(dirname(fileURLToPath(import.meta.url)), "..");
const SOURCE_URL = "https://models.dev/api.json";
const DEFAULT_INPUT = join(process.env.TEMP ?? tmpdir(), "models-dev-api.json");
const DEFAULT_OUTPUT = join(REPO_ROOT, "src-tauri", "assets", "llm-providers.json");

const MIN_PROVIDERS = 75;
const MAX_OUTPUT_BYTES = Math.floor(1.5 * 1024 * 1024);
const PROVIDER_ID = /^[a-z0-9][a-z0-9._-]{0,63}$/;

const ALLOWED_NPM = new Set([
  "@ai-sdk/openai-compatible",
  "@ai-sdk/openai",
  "@ai-sdk/anthropic",
  "@ai-sdk/google",
]);

const EXCLUDED_PROVIDERS = new Set([
  "amazon-bedrock",
  "google-vertex",
  "google-vertex-anthropic",
  "azure-cognitive-services",
  "vercel",
  "cloudflare-ai-gateway",
  "gitlab",
  "sap-ai-core",
  "watsonx",
  "qvac",
  "salad-cloud",
  "copilot",
  "chatgpt",
]);

// Keep in sync with `NON_CHAT_MODEL_MARKERS` in `src-tauri/src/llm/providers.rs`.
const NON_CHAT_MARKERS = [
  "audio",
  "bert",
  "bge",
  "dall-e",
  "diffusion",
  "embed",
  "flux",
  "guard",
  "image",
  "imagen",
  "moderation",
  "realtime",
  "rerank",
  "sora",
  "transcrib",
  "tts",
  "veo",
  "whisper",
];

// Every id the app exposed before the catalog existed, plus the `google` alias
// target. These survive even when Models.dev omits them or leaves `api` empty.
// `api` is only a display/validation value for registry-backed providers.
const PINNED_PROVIDERS = [
  {
    id: "openai",
    name: "OpenAI",
    api: "https://api.openai.com/v1",
    npm: "@ai-sdk/openai",
    env: ["OPENAI_API_KEY"],
  },
  {
    id: "azure",
    name: "Azure OpenAI",
    api: "",
    npm: "@ai-sdk/azure",
    env: ["AZURE_API_KEY"],
  },
  {
    id: "anthropic",
    name: "Anthropic",
    api: "https://api.anthropic.com",
    npm: "@ai-sdk/anthropic",
    env: ["ANTHROPIC_API_KEY"],
  },
  {
    id: "deepseek",
    name: "DeepSeek",
    api: "https://api.deepseek.com",
    npm: "@ai-sdk/openai-compatible",
    env: ["DEEPSEEK_API_KEY"],
  },
  {
    id: "groq",
    name: "Groq",
    api: "https://api.groq.com/openai/v1",
    npm: "@ai-sdk/groq",
    env: ["GROQ_API_KEY"],
  },
  {
    id: "hyperbolic",
    name: "Hyperbolic",
    api: "https://api.hyperbolic.xyz",
    npm: "@ai-sdk/openai-compatible",
    env: ["HYPERBOLIC_API_KEY"],
  },
  {
    id: "mira",
    name: "Mira",
    api: "https://api.mira.network",
    npm: "@ai-sdk/openai-compatible",
    env: ["MIRA_API_KEY"],
  },
  {
    id: "perplexity",
    name: "Perplexity",
    api: "https://api.perplexity.ai",
    npm: "@ai-sdk/perplexity",
    env: ["PERPLEXITY_API_KEY"],
  },
  {
    id: "together",
    name: "Together AI",
    api: "https://api.together.xyz",
    npm: "@ai-sdk/openai-compatible",
    env: ["TOGETHER_API_KEY"],
  },
  {
    id: "huggingface",
    name: "Hugging Face",
    api: "https://router.huggingface.co/v1",
    npm: "@ai-sdk/openai-compatible",
    env: ["HF_TOKEN"],
  },
  {
    id: "mistral",
    name: "Mistral",
    api: "https://api.mistral.ai",
    npm: "@ai-sdk/mistral",
    env: ["MISTRAL_API_KEY"],
  },
  {
    id: "openrouter",
    name: "OpenRouter",
    api: "https://openrouter.ai/api/v1",
    npm: "@openrouter/ai-sdk-provider",
    env: ["OPENROUTER_API_KEY"],
  },
  {
    id: "venice",
    name: "Venice AI",
    api: "https://api.venice.ai/api/v1",
    npm: "venice-ai-sdk-provider",
    env: ["VENICE_API_KEY"],
  },
  {
    id: "doubleword",
    name: "Doubleword",
    api: "https://api.doubleword.ai/v1",
    npm: "@ai-sdk/openai-compatible",
    env: ["DOUBLEWORD_API_KEY"],
  },
  {
    id: "zai",
    name: "Z.AI",
    api: "https://api.z.ai/api/paas/v4",
    npm: "@ai-sdk/openai-compatible",
    env: ["ZHIPU_API_KEY"],
  },
  {
    id: "minimax",
    name: "MiniMax",
    api: "https://api.minimax.io/anthropic/v1",
    npm: "@ai-sdk/anthropic",
    env: ["MINIMAX_API_KEY"],
  },
  {
    id: "moonshot",
    name: "Moonshot",
    api: "https://api.moonshot.ai/v1",
    npm: "@ai-sdk/openai-compatible",
    env: ["MOONSHOT_API_KEY"],
  },
  {
    id: "xiaomimimo",
    name: "Xiaomi MiMo",
    api: "https://api.xiaomimimo.com/v1",
    npm: "@ai-sdk/openai-compatible",
    env: ["XIAOMIMIMO_API_KEY"],
  },
  {
    id: "cohere",
    name: "Cohere",
    api: "https://api.cohere.ai/compatibility/v1",
    npm: "@ai-sdk/cohere",
    env: ["COHERE_API_KEY"],
  },
  {
    id: "xai",
    name: "xAI",
    api: "https://api.x.ai/v1",
    npm: "@ai-sdk/xai",
    env: ["XAI_API_KEY"],
  },
  {
    id: "gcp.gemini",
    name: "Google Gemini",
    api: "https://generativelanguage.googleapis.com",
    npm: "@ai-sdk/google",
    env: ["GEMINI_API_KEY"],
  },
  {
    id: "google",
    name: "Google",
    api: "https://generativelanguage.googleapis.com",
    npm: "@ai-sdk/google",
    env: ["GOOGLE_GENERATIVE_AI_API_KEY", "GEMINI_API_KEY"],
  },
];

function parseArgs(argv) {
  const options = { input: DEFAULT_INPUT, output: DEFAULT_OUTPUT, fetch: false };
  for (let index = 0; index < argv.length; index += 1) {
    const arg = argv[index];
    if (arg === "--input") {
      options.input = resolve(argv[index + 1] ?? "");
      index += 1;
    } else if (arg === "--output") {
      options.output = resolve(argv[index + 1] ?? "");
      index += 1;
    } else if (arg === "--fetch") {
      options.fetch = true;
    } else if (arg === "--help" || arg === "-h") {
      console.log("Usage: node scripts/generate-llm-providers.mjs [--input <path>] [--output <path>] [--fetch]");
      process.exit(0);
    } else {
      throw new Error(`Unknown argument: ${arg}`);
    }
  }
  return options;
}

async function loadSnapshot(options) {
  try {
    return await readFile(options.input, "utf8");
  } catch (error) {
    if (error.code !== "ENOENT" || !options.fetch) {
      throw new Error(
        `Cannot read ${options.input}. Run with --fetch to download ${SOURCE_URL}.`,
        { cause: error },
      );
    }
    const response = await fetch(SOURCE_URL);
    if (!response.ok) {
      throw new Error(`Downloading ${SOURCE_URL} failed: ${response.status}`);
    }
    const text = await response.text();
    await mkdir(dirname(options.input), { recursive: true });
    await writeFile(options.input, text);
    return text;
  }
}

function nonEmpty(value) {
  if (typeof value !== "string") {
    return undefined;
  }
  const trimmed = value.trim();
  return trimmed === "" ? undefined : trimmed;
}

function positiveInt(value) {
  return Number.isInteger(value) && value > 0 ? value : undefined;
}

function parseHttpsBaseUrl(value) {
  if (!value) {
    return undefined;
  }
  let url;
  try {
    url = new URL(value);
  } catch {
    return undefined;
  }
  if (url.protocol !== "https:" || url.username || url.password || url.search || url.hash) {
    return undefined;
  }
  return url;
}

function normalizeApi(value) {
  const url = parseHttpsBaseUrl(value);
  if (!url) {
    return undefined;
  }
  const path = url.pathname.replace(/\/+$/, "");
  return `${url.protocol}//${url.host}${path}`;
}

function isChatModel(model) {
  const output = Array.isArray(model.modalities?.output) ? model.modalities.output : [];
  if (!output.includes("text") || model.status === "deprecated") {
    return false;
  }
  const id = String(model.id ?? "").toLowerCase();
  return !NON_CHAT_MARKERS.some((marker) => id.includes(marker));
}

function projectModel(model) {
  const projected = {
    id: String(model.id),
    name: nonEmpty(model.name) ?? String(model.id),
  };
  const context = positiveInt(model.limit?.context);
  const output = positiveInt(model.limit?.output);
  if (context !== undefined) {
    projected.context_window = context;
  }
  if (output !== undefined) {
    projected.max_output_tokens = output;
  }
  return projected;
}

function projectModels(source) {
  const models = source?.models && typeof source.models === "object" ? Object.values(source.models) : [];
  return models
    .filter(isChatModel)
    .map(projectModel)
    .sort((left, right) => left.id.localeCompare(right.id));
}

function projectProvider(id, source, models, pinned) {
  return {
    id,
    name: nonEmpty(source.name) ?? id,
    api: nonEmpty(source.api) ?? "",
    npm: nonEmpty(source.npm) ?? "",
    env: Array.isArray(source.env) ? source.env.map(nonEmpty).filter(Boolean) : [],
    doc: nonEmpty(source.doc) ?? "",
    pinned,
    models,
  };
}

function overlay(pinned, upstream) {
  if (!upstream) {
    return pinned;
  }
  return {
    ...pinned,
    name: nonEmpty(upstream.name) ?? pinned.name,
    api: nonEmpty(upstream.api) ?? pinned.api,
    npm: nonEmpty(upstream.npm) ?? pinned.npm,
    env: Array.isArray(upstream.env) && upstream.env.length > 0 ? upstream.env : pinned.env,
    doc: nonEmpty(upstream.doc) ?? "",
  };
}

function buildPinned(upstream) {
  return PINNED_PROVIDERS.map((pinned) => {
    const source = upstream[pinned.id];
    return projectProvider(pinned.id, overlay(pinned, source), projectModels(source), true);
  });
}

function buildCurated(upstream, pinnedIds) {
  const candidates = [];
  for (const [id, source] of Object.entries(upstream)) {
    if (pinnedIds.has(id) || EXCLUDED_PROVIDERS.has(id)) {
      continue;
    }
    if (!ALLOWED_NPM.has(source.npm) || !parseHttpsBaseUrl(source.api)) {
      continue;
    }
    if (!Array.isArray(source.env) || source.env.length === 0) {
      continue;
    }
    const models = projectModels(source);
    if (models.length === 0) {
      continue;
    }
    candidates.push(projectProvider(id, source, models, false));
  }
  return candidates;
}

function dedupeByApi(pinned, candidates) {
  const usedApis = new Set(pinned.map((provider) => normalizeApi(provider.api)).filter(Boolean));
  const sorted = [...candidates].sort(
    (left, right) =>
      right.models.length - left.models.length ||
      left.id.length - right.id.length ||
      left.id.localeCompare(right.id),
  );
  const kept = [];
  for (const provider of sorted) {
    const key = normalizeApi(provider.api);
    if (key && usedApis.has(key)) {
      continue;
    }
    if (key) {
      usedApis.add(key);
    }
    kept.push(provider);
  }
  return kept;
}

function validate(providers) {
  const seen = new Set();
  const pinnedIds = new Set(PINNED_PROVIDERS.map((provider) => provider.id));
  for (const provider of providers) {
    if (!PROVIDER_ID.test(provider.id)) {
      throw new Error(`Invalid provider id: ${provider.id}`);
    }
    if (seen.has(provider.id)) {
      throw new Error(`Duplicate provider id: ${provider.id}`);
    }
    seen.add(provider.id);
    if (provider.api !== "" && !parseHttpsBaseUrl(provider.api)) {
      throw new Error(`Invalid base URL for ${provider.id}: ${provider.api}`);
    }
    if (provider.api === "" && !pinnedIds.has(provider.id)) {
      throw new Error(`Non-pinned provider ${provider.id} has no base URL`);
    }
  }
  for (const id of pinnedIds) {
    if (!seen.has(id)) {
      throw new Error(`Pinned provider missing from the output: ${id}`);
    }
  }
  if (providers.length < MIN_PROVIDERS) {
    throw new Error(`Only ${providers.length} providers survived; expected at least ${MIN_PROVIDERS}`);
  }
}

async function main() {
  const options = parseArgs(process.argv.slice(2));
  const snapshot = JSON.parse(await loadSnapshot(options));
  if (!snapshot || typeof snapshot !== "object" || Array.isArray(snapshot)) {
    throw new Error("Models.dev snapshot must be an object keyed by provider id");
  }

  const pinned = buildPinned(snapshot);
  const pinnedIds = new Set(PINNED_PROVIDERS.map((provider) => provider.id));
  const curated = dedupeByApi(pinned, buildCurated(snapshot, pinnedIds));
  const providers = [...pinned, ...curated].sort((left, right) => left.id.localeCompare(right.id));

  validate(providers);

  const payload = {
    generated_at: new Date().toISOString(),
    source: SOURCE_URL,
    providers,
  };
  const json = `${JSON.stringify(payload)}\n`;
  const bytes = Buffer.byteLength(json, "utf8");
  if (bytes > MAX_OUTPUT_BYTES) {
    throw new Error(`Catalog is ${bytes} bytes; budget is ${MAX_OUTPUT_BYTES}`);
  }

  await mkdir(dirname(options.output), { recursive: true });
  await writeFile(options.output, json);

  const models = providers.reduce((total, provider) => total + provider.models.length, 0);
  console.log(
    `Wrote ${providers.length} providers and ${models} models to ${options.output} (${bytes} bytes)`,
  );
}

main().catch((error) => {
  console.error(error.message);
  process.exitCode = 1;
});

