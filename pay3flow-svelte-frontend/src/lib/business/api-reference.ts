type JsonRecord = Record<string, unknown>;

export type ApiSchema = {
  $ref?: string;
  type?: string;
  format?: string;
  description?: string;
  nullable?: boolean;
  enum?: unknown[];
  example?: unknown;
  default?: unknown;
  items?: ApiSchema;
  properties?: Record<string, ApiSchema>;
  required?: string[];
};

type JsonMedia = { schema?: ApiSchema; example?: unknown };
export type ApiParameter = {
  name: string;
  in: string;
  description?: string;
  required?: boolean;
  schema?: ApiSchema;
};
export type ApiResponse = {
  description: string;
  content?: Record<string, JsonMedia>;
};
export type ApiOperation = {
  summary: string;
  description?: string;
  tags: string[];
  parameters?: ApiParameter[];
  security?: Record<string, unknown>[];
  requestBody?: { required?: boolean; content?: Record<string, JsonMedia> };
  responses: Record<string, ApiResponse>;
};
export type ApiEndpoint = ApiOperation & { id: string; path: string; method: string };
export type ApiReference = {
  openapi: string;
  info: { title: string; version: string };
  servers?: unknown[];
  paths: Record<string, Record<string, ApiOperation>>;
  components: {
    schemas: Record<string, ApiSchema>;
    securitySchemes: Record<string, { description?: string }>;
  };
};

const methods = ["get", "post", "put", "patch", "delete", "head", "options", "trace"];
const schemaPrefix = "#/components/schemas/";
const groupNames = ["Payments", "Transfers", "Hosted checkout", "Projects and tokens", "Usage and webhooks", "Wallet sessions"];

function isRecord(value: unknown): value is JsonRecord {
  return value !== null && typeof value === "object" && !Array.isArray(value);
}

export function b2bReference(document: unknown): ApiReference | null {
  if (!isRecord(document) || typeof document.openapi !== "string" || !document.openapi.startsWith("3.")
    || !isRecord(document.info) || !isRecord(document.paths)) return null;

  const paths: ApiReference["paths"] = {};
  const credentials = new Set<string>();
  for (const [path, item] of Object.entries(document.paths)) {
    if (!path.startsWith("/") || !isRecord(item)) continue;
    for (const method of methods) {
      const operation = item[method];
      if (!isRecord(operation) || !Array.isArray(operation.tags) || !operation.tags.includes("B2B")
        || typeof operation.summary !== "string" || !isRecord(operation.responses)) continue;
      const endpoint = operation as ApiOperation;
      (paths[path] ??= {})[method] = endpoint;
      for (const requirement of endpoint.security ?? []) {
        Object.keys(requirement).forEach(name => credentials.add(name));
      }
    }
  }

  const components = isRecord(document.components) ? document.components : {};
  const schemas = isRecord(components.schemas) ? components.schemas : {};
  const securitySchemes = isRecord(components.securitySchemes) ? components.securitySchemes : {};
  const usedSecuritySchemes: ApiReference["components"]["securitySchemes"] = {};
  for (const name of credentials) {
    const scheme = securitySchemes[name];
    if (Object.hasOwn(securitySchemes, name) && isRecord(scheme)) {
      usedSecuritySchemes[name] = { ...scheme, description: typeof scheme.description === "string" ? scheme.description : undefined };
    }
  }
  const usedSchemas = new Map<string, ApiSchema>();
  function collect(value: unknown) {
    if (Array.isArray(value)) {
      value.forEach(collect);
    } else if (isRecord(value)) {
      const ref = value.$ref;
      if (typeof ref === "string" && ref.startsWith(schemaPrefix)) {
        const name = ref.slice(schemaPrefix.length);
        const schema = schemas[name];
        if (Object.hasOwn(schemas, name) && isRecord(schema) && !usedSchemas.has(name)) {
          usedSchemas.set(name, schema);
          collect(schema);
        }
      }
      Object.values(value).forEach(collect);
    }
  }
  collect(paths);

  return {
    openapi: document.openapi,
    info: {
      title: "Pay3Flow B2B API",
      version: typeof document.info.version === "string" ? document.info.version : "1",
    },
    servers: Array.isArray(document.servers) ? document.servers : undefined,
    paths,
    components: {
      schemas: Object.fromEntries(usedSchemas),
      securitySchemes: usedSecuritySchemes,
    },
  };
}

function endpointGroup(path: string) {
  if (path === "/api/v1/payments") return 0;
  if (path.startsWith("/api/v1/")) return 1;
  if (path.startsWith("/pay/")) return 2;
  if (path.startsWith("/api/b2b/session")) return 5;
  if (path.startsWith("/api/b2b/projects") && !path.endsWith("/activity")) return 3;
  return 4;
}

export function endpointGroups(paths: ApiReference["paths"]) {
  const groups: { name: string; endpoints: ApiEndpoint[] }[] = groupNames.map(name => ({ name, endpoints: [] }));
  for (const [path, operations] of Object.entries(paths)) {
    for (const [method, operation] of Object.entries(operations)) {
      const id = `${method}-${path.slice(1).replaceAll(/[^a-zA-Z0-9_]+/g, "-").replace(/-$/, "")}`;
      groups[endpointGroup(path)].endpoints.push({ ...operation, id, path, method: method.toUpperCase() });
    }
  }
  return groups.filter(group => group.endpoints.length);
}

export function resolveSchema(schema: ApiSchema, schemas: ApiReference["components"]["schemas"]) {
  return schema.$ref?.startsWith(schemaPrefix) ? schemas[schema.$ref.slice(schemaPrefix.length)] ?? schema : schema;
}

export function schemaType(schema?: ApiSchema): string {
  if (!schema) return "Any";
  if (schema.type === "array") return `${schemaType(schema.items)}[]`;
  return schema.$ref?.split("/").at(-1) ?? schema.type ?? (schema.properties ? "object" : "Any");
}

export function apiExample(media: JsonMedia | undefined, schemas: ApiReference["components"]["schemas"]): unknown {
  if (!media) return undefined;
  if (media.example !== undefined) return media.example;
  if (!media.schema) return undefined;
  const schema = resolveSchema(media.schema, schemas);
  if (schema.example !== undefined) return schema.example;
  if (schema.type === "array" && schema.items) {
    const example = resolveSchema(schema.items, schemas).example;
    if (example !== undefined) return [example];
  }
}

export function curlExample(endpoint: ApiEndpoint, schemas: ApiReference["components"]["schemas"]): string | null {
  const request = endpoint.requestBody?.content?.["application/json"];
  const body = apiExample(request, schemas);
  if (endpoint.requestBody && body === undefined) return null;
  const path = endpoint.path.replaceAll(/\{(\w+)\}/g, (_, name: string) => "\${" + name.toUpperCase() + "}");
  const lines = [`curl${endpoint.method === "GET" ? "" : ` -X ${endpoint.method}`} "\${PAY3FLOW_API_URL}${path}"`];
  if (endpoint.security?.some(requirement => Object.keys(requirement).length)) {
    lines.push('-H "Authorization: Bearer ${PAY3FLOW_TOKEN}"');
  }
  for (const parameter of endpoint.parameters ?? []) {
    if (parameter.in === "header" && (parameter.required || parameter.name === "Idempotency-Key")) {
      lines.push(`-H "${parameter.name}: \${${parameter.name.toUpperCase().replaceAll("-", "_")}}"`);
    }
  }
  if (body !== undefined) {
    lines.push("-H 'Content-Type: application/json'");
    lines.push(`--data '${JSON.stringify(body, null, 2).replaceAll("'", "'\\''")}'`);
  }
  return lines.join(" \\\n  ");
}
